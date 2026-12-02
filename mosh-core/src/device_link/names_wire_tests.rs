use super::{
    identity::DeviceIdentity,
    names_wire::{self, NameMessage},
};
use crate::{persistence::Persistence, test_temp_directory::TempDirectory};
use ed25519_dalek::SigningKey;
use std::sync::Arc;

fn identity(dir: &TempDirectory, name: &str, seed: u8) -> DeviceIdentity {
    let store = Arc::new(Persistence::open_with_dek(&dir.path().join(name), [seed; 32]).unwrap());
    let peer = hex::encode(
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .as_bytes(),
    );
    DeviceIdentity::open(store, &peer).unwrap()
}

fn assert_tampering_rejected(
    recipient: &DeviceIdentity,
    packet: &[u8],
    field: &str,
    value: serde_json::Value,
) {
    let mut body: serde_json::Value =
        serde_json::from_slice(packet.strip_prefix(names_wire::PREFIX).unwrap()).unwrap();
    body["message"]["Request"][field] = value;
    assert!(serde_json::from_value::<NameMessage>(body["message"].clone()).is_ok());
    let mut forged = names_wire::PREFIX.to_vec();
    forged.extend(serde_json::to_vec(&body).unwrap());
    assert!(names_wire::open(recipient, &forged).is_err());
}

#[test]
fn personal_metadata_requires_current_account_recipient_roster_and_signature() {
    let dir = TempDirectory::new("mosh-name-auth");
    let mut root = identity(&dir, "root", 11);
    let mut second = identity(&dir, "second", 12);
    let outsider = identity(&dir, "outsider", 13);
    let linked = root
        .roster()
        .extend(second.device().clone(), &root.key())
        .unwrap();
    root.adopt_roster(linked.clone()).unwrap();
    let mut record = second.record.clone();
    record.roster = linked;
    second.update(record).unwrap();
    let packet = names_wire::seal(
        &root,
        &second.device().device_id,
        NameMessage::Request {
            after: None,
            request_id: [7; 16],
        },
    )
    .unwrap();
    assert!(names_wire::open(&second, &packet).is_ok());
    assert!(names_wire::open(&root, &packet).is_err());
    assert!(names_wire::open(&outsider, &packet).is_err());
    assert_tampering_rejected(&second, &packet, "after", "channel:tampered".into());
    assert_tampering_rejected(
        &second,
        &packet,
        "request_id",
        serde_json::to_value([8u8; 16]).unwrap(),
    );
    let revoked = root
        .roster()
        .revoke(&second.device().device_id, &root.key())
        .unwrap();
    second.adopt_roster(revoked.clone()).unwrap();
    root.adopt_roster(revoked).unwrap();
    assert!(names_wire::open(&second, &packet).is_err());
    assert!(names_wire::seal(
        &second,
        &root.device().device_id,
        NameMessage::Request {
            after: None,
            request_id: [7; 16]
        }
    )
    .is_err());
}

/// A build that does not know a metadata variant drops the packet, as the
/// builds before the contact address variants do with those, and keeps
/// reading the packets it knows.
#[test]
fn a_variant_this_build_does_not_know_is_dropped_without_breaking_the_channel() {
    let dir = TempDirectory::new("mosh-name-unknown-variant");
    let mut root = identity(&dir, "root", 21);
    let mut second = identity(&dir, "second", 22);
    let linked = root
        .roster()
        .extend(second.device().clone(), &root.key())
        .unwrap();
    root.adopt_roster(linked.clone()).unwrap();
    let mut record = second.record.clone();
    record.roster = linked;
    second.update(record).unwrap();
    let known = names_wire::seal(
        &root,
        &second.device().device_id,
        NameMessage::ContactSaved {
            digest: "0".repeat(64),
        },
    )
    .unwrap();
    let mut body: serde_json::Value =
        serde_json::from_slice(known.strip_prefix(names_wire::PREFIX).unwrap()).unwrap();
    body["message"] = serde_json::json!({"ContactFromTheFuture": {"digest": "0"}});
    let mut input = names_wire::PREFIX.to_vec();
    input.extend(
        serde_json::to_vec(&(
            &body["user"],
            &body["sender"],
            &body["recipient"],
            &body["roster_hash"],
            &body["message"],
        ))
        .unwrap(),
    );
    let signature = ed25519_dalek::Signer::sign(&root.key(), &input);
    body["signature"] = hex::encode(signature.to_bytes()).into();
    let mut unknown = names_wire::PREFIX.to_vec();
    unknown.extend(serde_json::to_vec(&body).unwrap());
    assert!(names_wire::open(&second, &unknown).is_err());
    assert!(names_wire::open(&second, &known).is_ok());
}
