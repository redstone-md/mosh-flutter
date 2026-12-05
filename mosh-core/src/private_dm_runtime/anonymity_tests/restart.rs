//! Chats with one contact come back from a restart together: no chat takes
//! a route before every chat told the policy whom it is with (ADR 0058).

use super::super::state_tests::{ALICE_ID, BOB_ID};
use super::super::tests::fresh_store;
use super::{exchange, Pair};
use crate::test_temp_directory::TempDirectory;

/// Alice and Bob on stores in `directory`, so Alice can restart.
fn stored_pair(directory: &TempDirectory) -> Pair {
    let stores = [ALICE_ID, BOB_ID].map(|peer| {
        let path = directory.path().join(format!("{peer}.redb"));
        fresh_store(&path, [peer.as_bytes()[0]; 32])
    });
    Pair::on(Some(stores))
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
    let mut pair = stored_pair(&directory);
    let [trusted, _] = trusted_before_untrusted(&mut pair);
    let before = pair.direct_traffic(ALICE_ID, &trusted);

    pair.alice = pair.restart(ALICE_ID);
    exchange(&mut pair, &trusted, "still over tor");

    assert_eq!(pair.direct_traffic(ALICE_ID, &trusted), before);
    assert!(pair.direct.announced_rooms(ALICE_ID).is_empty());
}
