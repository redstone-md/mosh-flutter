//! Which path a contact gets (MOSH-175). Each installation runs the routed
//! transport over two in-memory nets: `direct` stands in for Moss, where a
//! node is reached only once its owner announced it (MOSH-178), `tor` for
//! Tor, where a peer is reached only through the onion address learned from
//! the invitation or the handshake. A contact that is not trusted must never
//! cause traffic on the direct net, from either side.

use super::blob_route_tests::transfer;
use super::state_tests::{bodies_from, connect, invite, status_of, ALICE_ID, BOB_ID};
use super::*;
use std::time::Duration;

#[path = "anonymity_pair.rs"]
mod pair;
pub(super) use pair::{exchange, Pair};

#[path = "anonymity_tests/restart.rs"]
mod restart;

#[test]
fn an_untrusted_contact_never_gets_the_direct_path() {
    let mut pair = Pair::new();
    let session = pair.chat(false);

    exchange(&mut pair, &session, "hello over tor");
    pair.bob
        .send_message(&session, "and back".to_string())
        .unwrap();
    pair.alice.poll_session(&session).unwrap();
    assert_eq!(
        bodies_from(&mut pair.alice, &session, "Bob"),
        vec!["and back"]
    );
    assert!(
        transfer(&mut pair.alice, &mut pair.bob, &session),
        "the file arrives"
    );

    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Tor);
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Tor);
    assert!(pair.anonymous(ALICE_ID, &session) && pair.anonymous(BOB_ID, &session));
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), 0);
    assert_eq!(pair.direct_traffic(BOB_ID, &session), 0);
}

// The invitation names the handshake's room, so anyone holding it could
// wait there; a connected chat meets only in the room its handshake's
// secret names (ADR 0058).
#[test]
fn a_connected_trusted_chat_is_not_heard_in_the_room_its_invitation_names() {
    let mut pair = Pair::new();
    let session = pair.trusted_chat();
    let rooms = pair.direct.rooms_opened(ALICE_ID);
    let invited = rooms.iter().find(|room| room.starts_with("mesh-")).unwrap();
    // Past the grace in which a frame racing the move may still land there.
    pair.wait(Duration::from_secs(60));
    let watcher = pair.direct.endpoint("watcher");
    pair.direct
        .link_both("watcher", ALICE_ID, PeerTransport::Direct);
    pair.direct
        .link_both("watcher", BOB_ID, PeerTransport::Direct);
    let channels = super::session_channels(&session);
    watcher.open_room(invited, &channels, 0, None).unwrap();

    exchange(&mut pair, &session, "only for bob");
    pair.bob.send_message(&session, "and back".into()).unwrap();
    pair.alice.poll_session(&session).unwrap();

    assert!(watcher.drain().is_empty(), "the watcher heard the chat");
    assert!(!pair.tor.started(ALICE_ID) && !pair.tor.started(BOB_ID));
    let secret_room = |peer| {
        let rooms = pair.direct.rooms_opened(peer);
        rooms.into_iter().find(|room| room.starts_with("dmroom-"))
    };
    assert!(secret_room(ALICE_ID).is_some());
    assert_eq!(secret_room(ALICE_ID), secret_room(BOB_ID));
}

// The room a chat moved out of stays open for the grace only to hear a
// frame racing the move, so the node no longer tells it where it runs: an
// offline contact costs no announcements there.
#[test]
fn a_chat_that_moved_announces_itself_only_in_its_secret_room() {
    let mut pair = Pair::new();
    pair.trusted_chat();

    let open = pair.direct.open_room_names(ALICE_ID);
    assert!(open.iter().any(|room| room.starts_with("mesh-")));
    let announced = pair.direct.announced_rooms(ALICE_ID);
    assert_eq!(announced.len(), 1, "announced in {announced:?}");
    assert!(announced[0].starts_with("dmroom-"));
}

// Tor starts only when something needs it, so a pair who trust each other
// and meet over Moss never bring it up (MOSH-177).
#[test]
fn contacts_who_trust_each_other_never_start_tor() {
    let mut pair = Pair::new();
    let session = pair.trusted_chat();
    exchange(&mut pair, &session, "straight over moss");
    pair.wait(Duration::from_secs(600));
    exchange(&mut pair, &session, "still over moss");

    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Direct);
    assert!(!pair.tor.started(ALICE_ID));
    assert!(!pair.tor.started(BOB_ID));
}

// Bob trusts Alice, and she is in their room on Moss but silent: he gives
// Moss its chance before he brings Tor up for her (MOSH-177).
#[test]
fn a_trusted_contact_silent_on_moss_gets_tor_only_after_the_grace() {
    let mut pair = Pair::new();
    let invite = invite(&mut pair.alice);
    pair.alice
        .set_contact_trusted(&invite.session_id, true)
        .unwrap();
    pair.bob
        .accept_invite(AcceptInviteRequest {
            invite_uri: invite.invite_uri.clone(),
            display_name: "Bob".to_string(),
            listen_port: 0,
            static_peer: None,
            in_person: true,
        })
        .unwrap();
    pair.bob.poll_session(&invite.session_id).unwrap();
    assert!(!pair.tor.started(BOB_ID), "Bob gives Moss its chance first");

    pair.wait(Duration::from_secs(60));
    pair.bob.poll_session(&invite.session_id).unwrap();
    assert!(pair.tor.started(BOB_ID), "Alice is silent on Moss");
}

#[test]
fn a_text_waits_in_the_queue_while_tor_has_no_path() {
    let mut pair = Pair::new();
    let session = pair.chat(false);
    pair.tor.link_both(ALICE_ID, BOB_ID, PeerTransport::None);

    let sent = pair
        .alice
        .send_message(&session, "wait for tor".to_string())
        .unwrap();
    for _ in 0..3 {
        pair.alice.poll_session(&session).unwrap();
        pair.bob.poll_session(&session).unwrap();
    }
    assert_eq!(
        status_of(&mut pair.alice, &session, &sent.message_id),
        Some(MessageDeliveryStatus::Queued),
        "the direct path is right there, and still unused"
    );
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), 0);

    pair.tor.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
    pair.alice.poll_session(&session).unwrap();
    pair.bob.poll_session(&session).unwrap();
    assert_eq!(
        bodies_from(&mut pair.bob, &session, "Alice"),
        vec!["wait for tor"]
    );
}

// Trust is one-sided: Bob, who read the link in person, cannot tell that
// Alice still hides from him. She is not in their room on Moss, so his
// frame finds no peers there and he brings Tor up for her. She never told
// him where her node runs, so he reaches her directly only once she trusts
// him back.
#[test]
fn a_contact_added_in_person_is_trusted_but_reached_directly_only_once_it_trusts_back() {
    let mut pair = Pair::new();
    let invite = invite(&mut pair.alice);
    pair.alice.poll_session(&invite.session_id).unwrap();
    pair.bob
        .accept_invite(AcceptInviteRequest {
            invite_uri: invite.invite_uri.clone(),
            display_name: "Bob".to_string(),
            listen_port: 0,
            static_peer: None,
            in_person: true,
        })
        .unwrap();
    pair.bob.poll_session(&invite.session_id).unwrap();
    assert!(pair.tor.started(BOB_ID), "Alice is not on Moss");
    connect(&mut pair.alice, &mut pair.bob, &invite.session_id);
    let session = invite.session_id;

    assert!(pair.bob.poll_session(&session).unwrap().trusted);
    assert!(!pair.alice.poll_session(&session).unwrap().trusted);
    pair.bob
        .send_message(&session, "to you".to_string())
        .unwrap();
    pair.alice.poll_session(&session).unwrap();
    assert_eq!(
        bodies_from(&mut pair.alice, &session, "Bob"),
        vec!["to you"]
    );
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Tor);
    assert_eq!(pair.direct.learned_node(BOB_ID, ALICE_ID), None);
    assert_eq!(
        pair.direct_traffic(ALICE_ID, &session),
        0,
        "Alice never trusted Bob, so she still hides from him"
    );

    pair.alice.set_contact_trusted(&session, true).unwrap();
    exchange(&mut pair, &session, "now we both trust");
    pair.bob.poll_session(&session).unwrap();
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Direct);
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Direct);
}

#[test]
fn trust_set_by_hand_opens_and_closes_the_direct_path() {
    let mut pair = Pair::new();
    let session = pair.chat(true);

    let trusted = pair.alice.set_contact_trusted(&session, true).unwrap();
    assert!(trusted.trusted);
    exchange(&mut pair, &session, "now direct");
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Direct);
    let while_trusted = pair.direct_traffic(ALICE_ID, &session);
    assert!(while_trusted > 0);

    pair.alice.set_contact_trusted(&session, false).unwrap();
    exchange(&mut pair, &session, "anonymous again");
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Tor);
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), while_trusted);
}

#[test]
fn always_anonymous_takes_the_direct_path_from_trusted_contacts_too() {
    let mut pair = Pair::new();
    let session = pair.chat(true);
    pair.alice.set_contact_trusted(&session, true).unwrap();
    exchange(&mut pair, &session, "direct while allowed");
    let before = pair.direct_traffic(ALICE_ID, &session);
    assert!(!pair.anonymous(ALICE_ID, &session));

    pair.alice_settings.set_always_anonymous(true);
    exchange(&mut pair, &session, "tor for everyone");
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Tor);
    assert!(pair.anonymous(ALICE_ID, &session));
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), before);
}

// A wake shows the wake service the sender's address, so it takes the
// chat's route; a message request's opener is always a stranger.
#[test]
fn a_wake_goes_through_tor_exactly_when_its_chat_does() {
    use crate::conversation::wake::{Wake, WakePurpose};
    let wake = |purpose| Wake {
        service: String::new(),
        handle: "handle".to_string(),
        purpose,
    };
    let text = |chat: &str| {
        wake(WakePurpose::Message {
            chat: chat.to_string(),
            preview: None,
        })
    };
    let mut pair = Pair::new();
    let session = pair.chat(false);
    assert!(pair.alice.wake_through_tor(&text(&session)));

    pair.alice.set_contact_trusted(&session, true).unwrap();
    assert!(!pair.alice.wake_through_tor(&text(&session)));
    assert!(pair.alice.wake_through_tor(&wake(WakePurpose::Request)));

    pair.alice_settings.set_always_anonymous(true);
    assert!(pair.alice.wake_through_tor(&text(&session)));
}

// A settled chat comes back from a restart in its secret room only: the
// room its invitation names is neither joined nor announced in again, so
// someone holding the invitation never sees the new node (ADR 0058).
#[test]
fn a_settled_chat_comes_back_from_a_restart_in_its_secret_room_only() {
    let directory = crate::test_temp_directory::TempDirectory::new("mosh-settled-restart");
    let stores = [ALICE_ID, BOB_ID].map(|peer| {
        let path = directory.path().join(format!("{peer}.redb"));
        super::tests::fresh_store(&path, [peer.as_bytes()[0]; 32])
    });
    let mut pair = Pair::on(Some(stores));
    let session = pair.trusted_chat();
    exchange(&mut pair, &session, "before the restart");
    let before = pair.direct.rooms_opened(ALICE_ID).len();

    pair.alice = pair.restart(ALICE_ID);
    exchange(&mut pair, &session, "after the restart");

    let joined = pair.direct.rooms_opened(ALICE_ID).split_off(before);
    assert!(!joined.is_empty(), "the chat did not come back on Moss");
    assert!(
        joined.iter().all(|room| room.starts_with("dmroom-")),
        "joined {joined:?}"
    );
}

// A settled chat whose route goes anonymous and comes back within the grace
// opens its secret room alone: the invited room it left is not joined again.
#[test]
fn a_settled_chat_back_from_tor_never_rejoins_its_invited_room() {
    let mut pair = Pair::new();
    let session = pair.chat(true);
    pair.alice.set_contact_trusted(&session, true).unwrap();
    exchange(&mut pair, &session, "settled on moss");
    pair.alice_settings.set_always_anonymous(true);
    exchange(&mut pair, &session, "over tor");
    let before = pair.direct.rooms_opened(ALICE_ID).len();

    pair.alice_settings.set_always_anonymous(false);
    exchange(&mut pair, &session, "back on moss");

    let joined = pair.direct.rooms_opened(ALICE_ID).split_off(before);
    assert!(!joined.is_empty(), "the chat did not come back on Moss");
    assert!(
        joined.iter().all(|room| room.starts_with("dmroom-")),
        "joined {joined:?}"
    );
}

// A contact trusted in one chat and not in another is a stranger: the
// trusted chat goes over Tor as well, exactly as its header says, and the
// contact never hears where the node runs from then on (ADR 0058).
#[test]
fn a_chat_with_a_contact_untrusted_in_another_chat_goes_over_tor_as_its_header_says() {
    let mut pair = Pair::new();
    let trusted = pair.trusted_chat();
    exchange(&mut pair, &trusted, "straight over moss");
    assert_eq!(pair.path(ALICE_ID, &trusted), PeerTransport::Direct);

    let other = pair.chat(false);
    exchange(&mut pair, &other, "a second chat");
    let before = pair.direct_traffic(ALICE_ID, &trusted);
    exchange(&mut pair, &trusted, "now over tor");

    assert!(pair.anonymous(ALICE_ID, &trusted));
    assert_eq!(pair.path(ALICE_ID, &trusted), PeerTransport::Tor);
    assert_eq!(pair.direct_traffic(ALICE_ID, &trusted), before);
    assert!(pair.direct.announced_rooms(ALICE_ID).is_empty());
    assert_ne!(
        pair.direct.learned_node(BOB_ID, ALICE_ID),
        Some(pair.direct.node_of(ALICE_ID)),
        "Bob still knows where Alice's node runs"
    );
}
