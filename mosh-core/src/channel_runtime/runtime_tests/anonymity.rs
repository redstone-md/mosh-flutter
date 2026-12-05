//! Anyone may join a public channel, and Moss names the node that published
//! each of its frames. A member who holds a user's account id must find
//! nothing in the channel that ties that id to the user's node (MOSH-173).
use super::fixture::{Fixture, ROOM};
use super::*;
use crate::message_deletion::DeleteScope;
use crate::mls_crypto::MlsSessionCrypto;
use crate::moss_ffi::record_room_publishes;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;

/// Every way the account id could be spelled in a frame.
fn spellings(account: &[u8; 32]) -> Vec<String> {
    vec![
        hex::encode(account),
        hex::encode_upper(account),
        STANDARD.encode(account),
        URL_SAFE_NO_PAD.encode(account),
    ]
}

/// An invitation the user's account signed, aimed at `target`.
fn signed_invite(account: &ed25519_dalek::SigningKey, target: &str) -> String {
    let mut crypto = MlsSessionCrypto::new("owner").unwrap();
    crypto.create_group().unwrap();
    let owner = hex::encode(account.verifying_key().as_bytes());
    let raw = format!(
        "mosh://invite?mesh=mesh&session=session&moss={owner}&target={target}#fp={}",
        crypto.fingerprint()
    );
    crate::private_dm_runtime::invite_ownership::sign_invite(&raw, account, &crypto).unwrap()
}

#[test]
fn nothing_a_member_publishes_in_a_channel_names_its_account() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let frames = record_room_publishes();
    let mut user = Fixture::new();
    let reader = Fixture::new();
    let (mesh, node) = {
        let session = user.runtime.channels.get(ROOM).unwrap();
        (session.mesh_id.clone(), Arc::clone(&session.node))
    };
    let signer = node.account_signer().clone();
    let target = target_of(&reader);

    let sent = user.runtime.send(ROOM, "hello".into()).unwrap();
    user.runtime
        .send_attachment(
            ROOM,
            "a.txt".into(),
            "text/plain".into(),
            b"file".to_vec(),
            None,
            None,
        )
        .unwrap();
    user.runtime
        .delete_messages(ROOM, &[sent.message_id], DeleteScope::ForEveryone)
        .unwrap();
    user.runtime
        .send_dm_offer(ROOM, target.clone(), signed_invite(&signer, &target))
        .unwrap();
    user.runtime.poll(ROOM).unwrap();

    let published = frames.in_room(&mesh);
    assert!(published.len() >= 4, "the user's frames: {published:?}");
    let account = signer.verifying_key().to_bytes();
    for (channel, payload) in published {
        let text = String::from_utf8_lossy(&payload);
        for spelling in spellings(&account) {
            assert!(
                !text.contains(&spelling),
                "{channel} frame names the account: {text}"
            );
        }
    }
    // Moss already names the node beside every frame; an address claim
    // would only repeat it, so a channel makes none.
    assert!(!node.announces_in(&mesh));
}

fn target_of(fixture: &Fixture) -> String {
    fixture
        .runtime
        .channels
        .get(ROOM)
        .unwrap()
        .device_fingerprint
        .clone()
}
