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
