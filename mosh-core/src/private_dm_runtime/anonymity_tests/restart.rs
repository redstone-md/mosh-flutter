//! A restart and the route: chats with one contact come back together, so
//! no chat takes a route before every chat told the policy whom it is with
//! (ADR 0058), and a restarted side gives Moss its chance again.

use super::super::state_tests::{ALICE_ID, BOB_ID};
use super::super::tests::fresh_store;
use super::{exchange, Pair};
use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;
use std::sync::Arc;
use std::time::Duration;

/// Alice and Bob on stores in `directory`, so either can restart, with
/// Alice's store.
fn stored_pair(directory: &TempDirectory) -> (Pair, Arc<Persistence>) {
    let stores = [ALICE_ID, BOB_ID].map(|peer| {
        let path = directory.path().join(format!("{peer}.redb"));
        fresh_store(&path, [peer.as_bytes()[0]; 32])
    });
    let alice = Arc::clone(&stores[0]);
    (Pair::on(Some(stores)), alice)
}

/// Two chats with Bob, in the order a restart restores them (by session
/// id): Alice trusts the first and not the second.
fn trusted_before_untrusted(pair: &mut Pair) -> [String; 2] {
    let mut chats = [pair.chat(false), pair.chat(false)];
    chats.sort();
    pair.alice.set_contact_trusted(&chats[0], true).unwrap();
    for chat in &chats {
        exchange(pair, chat, "over tor");
    }
    chats
}

// A trusted chat restored before an untrusted chat with the same contact
// never joins Moss for the moment its sibling is not described yet.
#[test]
fn a_trusted_chat_restored_before_its_untrusted_sibling_never_goes_on_moss() {
    let directory = TempDirectory::new("mosh-restart-siblings");
    let (mut pair, _) = stored_pair(&directory);
    let [trusted, _] = trusted_before_untrusted(&mut pair);
    let before = pair.direct_traffic(ALICE_ID, &trusted);

    pair.alice = pair.restart(ALICE_ID);
    exchange(&mut pair, &trusted, "still over tor");

    assert_eq!(pair.direct_traffic(ALICE_ID, &trusted), before);
    assert!(pair.direct.announced_rooms(ALICE_ID).is_empty());
}

// Bob trusts Alice, and she is in their room on Moss but silent: back from
// a restart he gives Moss its chance before he brings Tor up for her
// (MOSH-177).
#[test]
fn a_trusted_contact_silent_on_moss_gets_tor_only_after_the_grace() {
    let directory = TempDirectory::new("mosh-restart-silent-contact");
    let (mut pair, _) = stored_pair(&directory);
    let session = pair.trusted_chat();
    exchange(&mut pair, &session, "both on moss");

    pair.bob = pair.restart(BOB_ID);
    pair.bob.poll_session(&session).unwrap();
    assert!(!pair.tor.started(BOB_ID), "Bob gives Moss its chance first");

    pair.wait(Duration::from_secs(60));
    pair.bob.poll_session(&session).unwrap();
    assert!(pair.tor.started(BOB_ID), "Alice is silent on Moss");
}

// A chat whose MLS state does not come back still holds its contact back:
// its record says it does not trust Bob, so the trusted chat stays on Tor.
#[test]
fn a_chat_that_fails_to_restore_still_keeps_its_untrusted_contact_off_moss() {
    let directory = TempDirectory::new("mosh-restart-broken-sibling");
    let (mut pair, alice_store) = stored_pair(&directory);
    let [trusted, untrusted] = trusted_before_untrusted(&mut pair);
    let before = pair.direct_traffic(ALICE_ID, &trusted);
    alice_store
        .put_mls_snapshot(&untrusted, b"not an MLS group")
        .unwrap();

    pair.alice = pair.restart(ALICE_ID);
    assert!(pair.alice.poll_session(&untrusted).is_err(), "it came back");
    exchange(&mut pair, &trusted, "still over tor");

    assert_eq!(pair.direct_traffic(ALICE_ID, &trusted), before);
    assert!(pair.direct.announced_rooms(ALICE_ID).is_empty());
}
