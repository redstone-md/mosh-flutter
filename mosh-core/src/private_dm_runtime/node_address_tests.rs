//! Nobody finds a node by account; a trusted contact is told it over MLS
//! and follows it to the next one (MOSH-178). Runs on the same two nets as
//! the route tests: Moss with private addresses, and Tor.

use super::anonymity_tests::{exchange, Pair};
use super::node_address::AddressClaim;
use super::state_tests::{ALICE_ID, BOB_ID};
use super::*;
use crate::node_addresses::NodeAddress;

/// Both sides trust each other and have talked, so each was told the
/// other's node.
fn trusted_pair() -> (Pair, String) {
    let mut pair = Pair::new();
    let session = pair.chat(true);
    pair.alice.set_contact_trusted(&session, true).unwrap();
    exchange(&mut pair, &session, "we trust each other");
    pair.alice.poll_session(&session).unwrap();
    (pair, session)
}

#[test]
fn nobody_reaches_a_node_by_the_account_alone() {
    let mut pair = Pair::new();
    let session = pair.chat(false);
    exchange(&mut pair, &session, "strangers");
    pair.bob
        .send_message(&session, "still".to_string())
        .unwrap();
    pair.alice.poll_session(&session).unwrap();

    assert_eq!(pair.direct.learned_node(ALICE_ID, BOB_ID), None);
    assert_eq!(pair.direct.learned_node(BOB_ID, ALICE_ID), None);
    let carol = pair.direct.endpoint("carol");
    pair.direct
        .link_both("carol", ALICE_ID, PeerTransport::Direct);
    assert_eq!(
        carol.reach(&AccountId::new(ALICE_ID)),
        PeerTransport::None,
        "a link to Alice's node and her account still give Carol nothing to dial"
    );
}

#[test]
fn a_trusted_contact_is_told_the_node_and_follows_it_to_a_new_one() {
    let (mut pair, session) = trusted_pair();
    assert_eq!(
        pair.direct.learned_node(ALICE_ID, BOB_ID),
        Some(pair.direct.node_of(BOB_ID))
    );
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Direct);
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Direct);

    let old = pair.direct.node_of(BOB_ID);
    pair.direct.move_to_new_node(BOB_ID);
    assert_eq!(
        pair.path(ALICE_ID, &session),
        PeerTransport::Tor,
        "Bob's old node is gone, so Alice falls back to Tor"
    );

    exchange(&mut pair, &session, "after the network changed");
    pair.alice.poll_session(&session).unwrap();
    let new = pair.direct.node_of(BOB_ID);
    assert_ne!(new, old);
    assert_eq!(pair.direct.learned_node(ALICE_ID, BOB_ID), Some(new));
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Direct);
}

#[test]
fn a_restarted_contact_is_told_the_node_again() {
    let (mut pair, session) = trusted_pair();
    pair.direct.restart(BOB_ID);
    assert_eq!(pair.direct.learned_node(BOB_ID, ALICE_ID), None);

    exchange(&mut pair, &session, "Bob is back");
    pair.alice.poll_session(&session).unwrap();
    pair.bob.poll_session(&session).unwrap();

    assert_eq!(
        pair.direct.learned_node(BOB_ID, ALICE_ID),
        Some(pair.direct.node_of(ALICE_ID))
    );
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Direct);
}

#[test]
fn taking_trust_back_moves_the_node_the_contact_knew() {
    let (mut pair, session) = trusted_pair();
    let told = pair.direct.learned_node(BOB_ID, ALICE_ID);
    assert_eq!(told, Some(pair.direct.node_of(ALICE_ID)));

    pair.alice.set_contact_trusted(&session, false).unwrap();
    exchange(&mut pair, &session, "anonymous again");
    pair.bob.poll_session(&session).unwrap();

    assert_ne!(Some(pair.direct.node_of(ALICE_ID)), told);
    assert_eq!(pair.direct.learned_node(BOB_ID, ALICE_ID), told);
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Tor);
}

#[test]
fn always_anonymous_tells_no_contact_the_node() {
    let mut pair = Pair::new();
    let session = pair.chat(true);
    pair.alice_settings.set_always_anonymous(true);
    pair.alice.set_contact_trusted(&session, true).unwrap();
    exchange(&mut pair, &session, "trusted, still hidden");
    pair.bob.poll_session(&session).unwrap();

    assert_eq!(pair.direct.learned_node(BOB_ID, ALICE_ID), None);
    assert_eq!(pair.path(BOB_ID, &session), PeerTransport::Tor);
}

/// A room still on Moss would announce the new node to the contact, so the
/// node moves only after every chat left the direct path.
#[test]
fn turning_always_anonymous_on_leaves_every_direct_room_before_the_node_moves() {
    let (pair, _session) = trusted_pair();
    assert!(pair.direct.open_rooms(ALICE_ID) > 0);
    let old = pair.direct.node_of(ALICE_ID);

    pair.alice_settings.set_always_anonymous(true);
    pair.alice.move_node();

    assert_eq!(pair.direct.open_rooms(ALICE_ID), 0);
    assert_ne!(pair.direct.node_of(ALICE_ID), old);
}

#[test]
fn a_member_cannot_place_another_account_on_a_node() {
    let (mut pair, session) = trusted_pair();
    let claim = AddressClaim {
        account: AccountId::new("carol"),
        address: NodeAddress {
            node: "node-of-bob-posing-as-carol".to_string(),
            since_ms: 99,
        },
    };
    let forged = pair
        .bob
        .session_mut(&session)
        .unwrap()
        .crypto
        .encrypt_json(&claim)
        .unwrap();

    let alice = pair.alice.session_mut(&session).unwrap();
    assert!(alice.accept_node_address(&forged).is_err());
    assert_eq!(pair.direct.learned_node(ALICE_ID, "carol"), None);
}

/// Knowing where an untrusted contact runs, from a channel or group both
/// are in, still gives the chat no direct path.
#[test]
fn a_known_node_does_not_open_the_direct_path_to_an_untrusted_contact() {
    let mut pair = Pair::new();
    let session = pair.chat(false);
    pair.direct.introduce(ALICE_ID, BOB_ID);
    pair.direct.introduce(BOB_ID, ALICE_ID);
    exchange(&mut pair, &session, "still strangers");
    pair.bob.poll_session(&session).unwrap();

    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Tor);
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), 0);
    assert_eq!(pair.direct_traffic(BOB_ID, &session), 0);
}
