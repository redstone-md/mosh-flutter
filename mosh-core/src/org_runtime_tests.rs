use super::*;
use crate::moss_ffi::{drain_received_messages, MOSS_TEST_LOCK};
use std::path::PathBuf;

const ORG_KEY_HEX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn bundle(mesh: &str) -> String {
    format!("mosh://org?mesh={mesh}&name=acme#org={ORG_KEY_HEX}")
}

fn org_key() -> SigningKey {
    SigningKey::from_bytes(&[2u8; 32])
}

fn org_key_hex() -> String {
    hex::encode(org_key().verifying_key().to_bytes())
}

fn org_bundle(mesh: &str) -> String {
    format!("mosh://org?mesh={mesh}&name=acme#org={}", org_key_hex())
}

fn signed_roster(version: u64, members: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut doc = serde_json::json!({
        "org_pubkey": org_key_hex(),
        "org_name": "acme",
        "version": version,
        "members": members
            .iter()
            .map(|(id, name, role)| serde_json::json!({
                "moss_peer_id": id, "name": name, "role": role,
            }))
            .collect::<Vec<_>>(),
    });
    org_roster::sign_roster(&mut doc, &org_key()).unwrap()
}

fn roster_wire(bytes: &[u8]) -> Vec<u8> {
    serde_json::to_vec(&OrgWire::Roster {
        roster_b64: encode(bytes),
    })
    .unwrap()
}

fn signed_wire(sender: &SigningKey, mesh: &str, message: &OrgMessage) -> Vec<u8> {
    let org = org_key_hex();
    let ctx = OrgContext {
        org_pubkey: &org,
        mesh_id: mesh,
        channel_kind: ORG_CHANNEL_KIND,
    };
    let env = org_envelope::sign(sender, &ctx, &serde_json::to_vec(message).unwrap());
    serde_json::to_vec(&OrgWire::Signed {
        payload_b64: encode(&env.payload),
        peer_id: env.peer_id,
        sig_b64: encode(&env.sig),
    })
    .unwrap()
}

fn identity_blob(seed: [u8; 32]) -> Vec<u8> {
    let key = SigningKey::from_bytes(&seed);
    let mut blob = vec![1u8];
    blob.extend_from_slice(&seed);
    blob.extend_from_slice(&key.verifying_key().to_bytes());
    blob.extend_from_slice(&[0u8; 64]);
    blob
}

fn owned_dm_invite(owner: &SigningKey, target: &str) -> String {
    let mut crypto = crate::mls_crypto::MlsSessionCrypto::new("DM owner").unwrap();
    crypto.create_group().unwrap();
    let peer = crate::account_id::AccountId::of_signer(owner);
    let raw = format!(
        "mosh://invite?mesh=peer&session=peer&moss={peer}&target={target}#fp={}",
        crypto.fingerprint()
    );
    crate::private_dm_runtime::invite_ownership::sign_invite(&raw, owner, &crypto).unwrap()
}

fn temp_persistence(tag: &str, seed: [u8; 32]) -> (Arc<Persistence>, PathBuf) {
    let mut path = std::env::temp_dir();
    path.push(format!("mosh-org-rt-{tag}-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = Persistence::open_with_dek(&path, [9u8; 32]).expect("store should open");
    p.put_account_key(&identity_blob(seed)).unwrap();
    (Arc::new(p), path)
}

#[path = "org_runtime_tests/bundle.rs"]
mod parsed_org_bundle;

#[path = "org_runtime_tests/roster.rs"]
mod roster;

#[path = "org_runtime_tests/offers.rs"]
mod offers;

#[path = "org_runtime_tests/offer_recovery.rs"]
mod offer_recovery;

// An org's members need not be trusted contacts, so "always anonymous" keeps
// its room off Moss: none of them hears where the node runs (ADR 0059).
#[test]
fn always_anonymous_keeps_an_org_room_off_moss() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();
    let (persistence, path) = temp_persistence("anonymous-org", [51u8; 32]);
    let moss = Arc::new(MossFfiRuntime::load_default().expect("moss should load"));
    let mut runtime = OrgRuntime::from_shared(moss, Some(persistence));
    runtime.follow_anonymity(true);
    let mesh = "orgmesh-anonymous";
    runtime
        .join_org(JoinOrgRequest {
            bundle_uri: org_bundle(mesh),
            display_name: "Alice".into(),
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
    let node = Arc::clone(&runtime.orgs[&org_key_hex()].node);
    assert!(!node.announces_in(mesh));

    runtime.follow_anonymity(false);
    assert!(node.announces_in(mesh));
    runtime.follow_anonymity(true);
    assert!(!node.announces_in(mesh));
    let _ = std::fs::remove_file(path);
}
