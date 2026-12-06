//! A chat from a build before trusted rooms has no room secret; it gets one
//! over its own MLS chat and leaves the room its invitation names (ADR 0058).

use crate::private_dm_runtime::anonymity_tests::{exchange, Pair};
use crate::private_dm_runtime::state_tests::{bodies_from, connect, ALICE_ID, BOB_ID};
use crate::private_dm_runtime::tests::fresh_store;
use crate::private_dm_runtime::*;
use crate::test_temp_directory::TempDirectory;
use std::time::Duration;

/// A trusted pair whose stores hold the chat the way a build before room
/// secrets wrote it, both sides restarted on them, and how many rooms each
/// side had opened by then.
fn upgraded_pair(directory: &TempDirectory) -> (Pair, String, Opened) {
    let stores = [
        fresh_store(&directory.path().join("alice.redb"), [51; 32]),
        fresh_store(&directory.path().join("bob.redb"), [52; 32]),
    ];
    let mut pair = Pair::on(Some(stores.clone()));
    let session = pair.trusted_chat();
    exchange(&mut pair, &session, "before the upgrade");
    let history = crate::conversation::history::History::new(DM_HISTORY);
    for store in &stores {
        let mut records: Vec<contracts::PersistedSession> = history.stored_conversations(store);
        let mut record = records.pop().expect("the chat is stored");
        record.moss_room = None;
        record.moss_room_settled = false;
        history.write_record(store, &session, &record).unwrap();
    }
    let opened = Opened([ALICE_ID, BOB_ID].map(|peer| pair.direct.rooms_opened(peer).len()));
    pair.alice = pair.restart(ALICE_ID);
    pair.bob = pair.restart(BOB_ID);
    (pair, session, opened)
}

struct Opened([usize; 2]);

impl Opened {
    /// The secret room `peer` last joined since the upgrade.
    fn secret_room(&self, pair: &Pair, peer: &str) -> Option<String> {
        let before = self.0[usize::from(peer != ALICE_ID)];
        let rooms = pair.direct.rooms_opened(peer);
        rooms
            .into_iter()
            .skip(before)
            .rev()
            .find(|room| room.starts_with("dmroom-"))
    }
}

#[test]
fn a_chat_from_before_room_secrets_moves_to_a_secret_room_without_a_new_invite() {
    let directory = TempDirectory::new("mosh-room-offer-upgrade");
    let (mut pair, session, opened) = upgraded_pair(&directory);
    connect(&mut pair.alice, &mut pair.bob, &session);
    poll_rounds(&mut pair, &session, 5);
    let invited = pair
        .direct
        .rooms_opened(ALICE_ID)
        .into_iter()
        .find(|room| room.starts_with("mesh-"))
        .unwrap();
    let watcher = pair.direct.endpoint("watcher");
    pair.direct
        .link_both("watcher", ALICE_ID, PeerTransport::Direct);
    pair.direct
        .link_both("watcher", BOB_ID, PeerTransport::Direct);
    watcher
        .open_room(&invited, &session_channels(&session), 0, None)
        .unwrap();

    exchange(&mut pair, &session, "after the move");
    pair.bob.send_message(&session, "and back".into()).unwrap();
    pair.alice.poll_session(&session).unwrap();

    assert!(bodies_from(&mut pair.alice, &session, "Bob").contains(&"and back".to_string()));
    assert!(watcher.drain().is_empty(), "the watcher heard the chat");
    assert!(!pair.tor.started(ALICE_ID) && !pair.tor.started(BOB_ID));
    assert!(opened.secret_room(&pair, ALICE_ID).is_some());
    assert_eq!(
        opened.secret_room(&pair, ALICE_ID),
        opened.secret_room(&pair, BOB_ID)
    );
}

// The offer is saved with the chat, so a drawer restarted before anyone
// confirmed it offers the same secret again rather than a second one.
#[test]
fn an_offer_lost_before_a_restart_still_moves_the_chat() {
    let directory = TempDirectory::new("mosh-room-offer-restart");
    let (mut pair, session, opened) = upgraded_pair(&directory);
    let offers = |_: &str, payload: &[u8]| String::from_utf8_lossy(payload).contains("RoomOffer");
    pair.direct.drop_frames(ALICE_ID, BOB_ID, offers);
    pair.direct.drop_frames(BOB_ID, ALICE_ID, offers);
    connect(&mut pair.alice, &mut pair.bob, &session);
    poll_rounds(&mut pair, &session, 3);
    let offered = opened
        .secret_room(&pair, ALICE_ID)
        .or(opened.secret_room(&pair, BOB_ID));
    assert!(offered.is_some(), "a drawer offered a secret");

    pair.direct.drop_frames(ALICE_ID, BOB_ID, |_, _| false);
    pair.direct.drop_frames(BOB_ID, ALICE_ID, |_, _| false);
    pair.alice = pair.restart(ALICE_ID);
    pair.bob = pair.restart(BOB_ID);
    connect(&mut pair.alice, &mut pair.bob, &session);
    poll_rounds(&mut pair, &session, 5);
    exchange(&mut pair, &session, "after the restart");

    assert_eq!(opened.secret_room(&pair, ALICE_ID), offered);
    assert_eq!(opened.secret_room(&pair, BOB_ID), offered);
}

fn poll_rounds(pair: &mut Pair, session: &str, rounds: usize) {
    for _ in 0..rounds {
        pair.wait(Duration::from_secs(15));
        pair.alice.poll_session(session).unwrap();
        pair.bob.poll_session(session).unwrap();
    }
}
