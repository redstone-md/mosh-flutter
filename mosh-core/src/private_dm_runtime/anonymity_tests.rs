//! Which path a contact gets (MOSH-175). Each installation runs the routed
//! transport over two in-memory nets: `direct` stands in for Moss, where a
//! node is reached only once its owner announced it (MOSH-178), `tor` for
//! Tor, where a peer is reached only through the onion address learned from
//! the invitation or the handshake. A contact that is not trusted must never
//! cause traffic on the direct net, from either side.

use super::blob_route_tests::transfer;
use super::state_tests::{bodies_from, connect, invite, status_of, ALICE_ID, BOB_ID};
use super::tests::temp_store;
use super::*;
use crate::private_dm_runtime::transport::memory::MemoryNet;

pub(super) struct Pair {
    pub direct: Arc<MemoryNet>,
    pub tor: Arc<MemoryNet>,
    pub alice: PrivateDmRuntime,
    pub bob: PrivateDmRuntime,
    pub alice_settings: Arc<AnonymitySettings>,
}

impl Pair {
    pub fn new() -> Self {
        let direct = MemoryNet::private_addresses();
        direct.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
        let tor = MemoryNet::onion_net();
        tor.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
        let alice_settings = AnonymitySettings::new(false);
        let alice = routed(&direct, &tor, ALICE_ID, Arc::clone(&alice_settings));
        let bob = routed(&direct, &tor, BOB_ID, AnonymitySettings::new(false));
        Self {
            direct,
            tor,
            alice,
            bob,
            alice_settings,
        }
    }

    /// Alice invites by link; Bob accepts it, read in person or not.
    pub fn chat(&mut self, bob_in_person: bool) -> String {
        let invite = invite(&mut self.alice);
        self.bob
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite.invite_uri.clone(),
                display_name: "Bob".to_string(),
                listen_port: 0,
                static_peer: None,
                in_person: bob_in_person,
            })
            .expect("Bob should accept the invite");
        connect(&mut self.alice, &mut self.bob, &invite.session_id);
        invite.session_id
    }

    /// Everything `peer` asked of the direct net: rooms, dials, room frames
    /// and streams.
    pub fn direct_traffic(&self, peer: &str, session_id: &str) -> usize {
        let frames: usize = session_channels(session_id)
            .iter()
            .map(|channel| self.direct.publish_attempts(peer, channel))
            .sum();
        frames
            + self.direct.stream_attempts(peer)
            + self.direct.connect_requests(peer).len()
            + self.direct.rooms_opened(peer).len()
    }

    pub fn path(&mut self, peer: &str, session_id: &str) -> PeerTransport {
        let runtime = if peer == ALICE_ID {
            &mut self.alice
        } else {
            &mut self.bob
        };
        runtime.poll_session(session_id).unwrap().transport
    }
}

fn routed(
    direct: &Arc<MemoryNet>,
    tor: &Arc<MemoryNet>,
    peer: &str,
    settings: Arc<AnonymitySettings>,
) -> PrivateDmRuntime {
    let transport = RoutedDmTransport::new(direct.endpoint(peer), tor.endpoint(peer), settings);
    PrivateDmRuntime::with_transport(transport, temp_store(), None)
}

pub(super) fn exchange(pair: &mut Pair, session_id: &str, body: &str) {
    pair.alice
        .send_message(session_id, body.to_string())
        .expect("a text never fails to queue");
    pair.bob.poll_session(session_id).unwrap();
    assert!(bodies_from(&mut pair.bob, session_id, "Alice").contains(&body.to_string()));
}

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
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), 0);
    assert_eq!(pair.direct_traffic(BOB_ID, &session), 0);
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

/// Trust is one-sided: Bob met Alice in person and trusts her, but she
/// never told him where her node runs, so he still reaches her over Tor.
#[test]
fn a_contact_added_in_person_is_trusted_but_reached_directly_only_once_it_trusts_back() {
    let mut pair = Pair::new();
    let session = pair.chat(true);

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

    pair.alice_settings.set_always_anonymous(true);
    exchange(&mut pair, &session, "tor for everyone");
    assert_eq!(pair.path(ALICE_ID, &session), PeerTransport::Tor);
    assert_eq!(pair.direct_traffic(ALICE_ID, &session), before);
}
