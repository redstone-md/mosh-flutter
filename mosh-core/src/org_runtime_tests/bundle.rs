use super::*;

fn refusal(uri: &str) -> String {
    ParsedOrgBundle::parse(uri).unwrap_err().to_string()
}

#[test]
fn a_complete_bundle() {
    assert_eq!(
        ParsedOrgBundle::parse(&bundle("orgmesh-1")).unwrap(),
        ParsedOrgBundle {
            org_pubkey: ORG_KEY_HEX.into(),
            org_name: "acme".into(),
            mesh_id: "orgmesh-1".into(),
            door: None,
        }
    );
}

#[test]
fn an_upper_case_org_key() {
    let uri = format!(
        "mosh://org?mesh=m&name=x#org={}",
        ORG_KEY_HEX.to_uppercase()
    );
    assert_eq!(
        ParsedOrgBundle::parse(&uri).unwrap(),
        ParsedOrgBundle {
            org_pubkey: ORG_KEY_HEX.into(),
            org_name: "x".into(),
            mesh_id: "m".into(),
            door: None,
        }
    );
}

#[test]
fn another_scheme() {
    assert_eq!(
        refusal(&format!("https://org?mesh=m&name=x#org={ORG_KEY_HEX}")),
        "invalid org bundle: not a mosh://org URI"
    );
}

#[test]
fn a_uri_that_does_not_parse() {
    assert_eq!(
        refusal(&format!("mosh://org:99999?mesh=m&name=x#org={ORG_KEY_HEX}")),
        "invalid org bundle: parse: invalid port number"
    );
}

#[test]
fn no_mesh() {
    assert_eq!(
        refusal(&format!("mosh://org?name=x#org={ORG_KEY_HEX}")),
        "invalid org bundle: missing mesh"
    );
}

#[test]
fn an_empty_mesh() {
    assert_eq!(
        refusal(&format!("mosh://org?mesh=&name=x#org={ORG_KEY_HEX}")),
        "invalid org bundle: missing mesh"
    );
}

#[test]
fn no_name() {
    assert_eq!(
        refusal(&format!("mosh://org?mesh=m#org={ORG_KEY_HEX}")),
        "invalid org bundle: missing name"
    );
}

#[test]
fn no_fragment() {
    assert_eq!(
        refusal("mosh://org?mesh=m&name=x"),
        "invalid org bundle: missing #org fragment"
    );
}

#[test]
fn a_fragment_without_org() {
    assert_eq!(
        refusal(&format!("mosh://org?mesh=m&name=x#{ORG_KEY_HEX}")),
        "invalid org bundle: fragment is not org=<pubkey>"
    );
}

#[test]
fn a_key_that_is_not_hex() {
    assert_eq!(
        refusal("mosh://org?mesh=m&name=x#org=zz"),
        "invalid org bundle: org pubkey must be 64 hex chars"
    );
}

#[test]
fn a_full_length_key_with_one_character_that_is_not_hex() {
    assert_eq!(
        refusal(&format!(
            "mosh://org?mesh=m&name=x#org=g{}",
            &ORG_KEY_HEX[1..]
        )),
        "invalid org bundle: org pubkey must be 64 hex chars"
    );
}

#[test]
fn a_key_one_character_short() {
    assert_eq!(
        refusal(&format!(
            "mosh://org?mesh=m&name=x#org={}",
            &ORG_KEY_HEX[1..]
        )),
        "invalid org bundle: org pubkey must be 64 hex chars"
    );
}

#[test]
fn a_key_one_character_long() {
    assert_eq!(
        refusal(&format!("mosh://org?mesh=m&name=x#org={ORG_KEY_HEX}a")),
        "invalid org bundle: org pubkey must be 64 hex chars"
    );
}

#[test]
fn a_door_reads_back_only_under_the_org_key_s_signature_for_its_mesh() {
    let door = OrgDoor {
        account: crate::account_id::AccountId::new("ab".repeat(32)),
        onion: crate::onion_address::OnionAddress::from_bytes([4; 32]),
    };
    let signed = with_door(&org_bundle("m"), &door, &org_key()).unwrap();
    let forged = with_door(&org_bundle("m"), &door, &SigningKey::from_bytes(&[8; 32])).unwrap();
    let moved = signed.replace("mesh=m", "mesh=n");

    assert_eq!(ParsedOrgBundle::parse(&signed).unwrap().door, Some(door));
    assert_eq!(ParsedOrgBundle::parse(&forged).unwrap().door, None);
    assert_eq!(ParsedOrgBundle::parse(&moved).unwrap().door, None);
}

// An admin moving the door signs the bundle again: the new door is the
// one a joiner knocks at.
#[test]
fn a_bundle_signed_with_a_new_door_names_only_that_door() {
    let door = |byte| OrgDoor {
        account: crate::account_id::AccountId::new(hex::encode([byte; 32])),
        onion: crate::onion_address::OnionAddress::from_bytes([byte; 32]),
    };
    let first = with_door(&org_bundle("m"), &door(1), &org_key()).unwrap();

    let moved = with_door(&first, &door(2), &org_key()).unwrap();

    assert_eq!(ParsedOrgBundle::parse(&moved).unwrap().door, Some(door(2)));
    assert_eq!(moved.matches("door_sig=").count(), 1);
}

// The bytes mosh-org's admin tool signs for a door, as its own test pins
// them (mosh-org src/bundle.rs,
// `the_door_is_signed_over_the_bytes_the_client_checks`). A client change
// to the `mosh-org-door-v1` claim would drop every door the tool signed.
#[test]
fn a_door_mosh_org_signed_reads_back() {
    use ed25519_dalek::Signer;
    const ONION: &str = "pg6mmjiyjmcrsslvykfwnntlaru7p5svn6y2ymmju6nubxndf4pscryd.onion";
    let key = SigningKey::from_bytes(&[7; 32]);
    let org = hex::encode(key.verifying_key().to_bytes());
    let account = "ab".repeat(32);
    let claim = format!(r#"["mosh-org-door-v1","{org}","orgmesh-1","{account}","{ONION}"]"#);
    let signature = hex::encode(key.sign(claim.as_bytes()).to_bytes());
    let uri = format!(
        "mosh://org?mesh=orgmesh-1&name=acme+co&door={account}&door_onion={ONION}\
         &door_sig={signature}#org={org}"
    );

    let door = ParsedOrgBundle::parse(&uri).unwrap().door.unwrap();

    assert_eq!(door.account.as_str(), account);
    assert_eq!(door.onion.to_string(), ONION);
}
