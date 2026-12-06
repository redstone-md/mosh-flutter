//! The pair the anonymity tests run on: Alice and Bob, each on the routed
//! transport over two in-memory nets, `direct` for Moss and `tor` for Tor,
//! on one controlled clock.

use crate::private_dm_runtime::state_tests::{bodies_from, connect, invite, ALICE_ID, BOB_ID};
use crate::private_dm_runtime::tests::temp_store;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) struct Pair {
    pub direct: Arc<MemoryNet>,
    pub tor: Arc<MemoryNet>,
    pub alice: PrivateDmRuntime,
    pub bob: PrivateDmRuntime,
    pub alice_settings: Arc<AnonymitySettings>,
    now: Arc<Mutex<Instant>>,
    /// Alice's and Bob's stores, when the pair outlives a restart.
    stores: Option<[Arc<Persistence>; 2]>,
}

impl Pair {
    pub fn new() -> Self {
        Self::on(None)
    }

    /// Alice and Bob, each runtime on the given store or none.
    pub(crate) fn on(stores: Option<[Arc<Persistence>; 2]>) -> Self {
        let direct = MemoryNet::private_addresses();
        direct.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
        let tor = MemoryNet::onion_net();
        tor.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
        let now = Arc::new(Mutex::new(Instant::now()));
        let alice_settings = AnonymitySettings::new(false);
        let alice = routed(
            &direct,
            &tor,
            ALICE_ID,
            &alice_settings,
            &now,
            stores.as_ref(),
        );
        let bob = routed(
            &direct,
            &tor,
            BOB_ID,
            &alice_settings,
            &now,
            stores.as_ref(),
        );
        Self {
            direct,
            tor,
            alice,
            bob,
            alice_settings,
            now,
            stores,
        }
    }

    /// `peer`'s runtime again, as after a restart: a new process, with Tor
    /// down until something needs it.
    pub(crate) fn restart(&self, peer: &str) -> PrivateDmRuntime {
        self.tor.stop_on_demand(peer);
        let mut runtime = routed(
            &self.direct,
            &self.tor,
            peer,
            &self.alice_settings,
            &self.now,
            self.stores.as_ref(),
        );
        runtime.rehydrate();
        runtime
    }

    pub(crate) fn wait(&self, time: Duration) {
        *self.now.lock().unwrap() += time;
    }

    /// Alice invites by link and trusts Bob before anything leaves; Bob
    /// reads the link in person.
    pub(crate) fn trusted_chat(&mut self) -> String {
        let invite = invite(&mut self.alice);
        self.alice
            .set_contact_trusted(&invite.session_id, true)
            .unwrap();
        self.bob
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite.invite_uri.clone(),
                display_name: "Bob".to_string(),
                listen_port: 0,
                static_peer: None,
                in_person: true,
            })
            .expect("Bob should accept the invite");
        connect(&mut self.alice, &mut self.bob, &invite.session_id);
        invite.session_id
    }

    /// Alice invites by link; Bob accepts it, read in person or not. Her
    /// service step runs before the link reaches Bob, which brings Tor up
    /// for a chat she does not trust.
    pub fn chat(&mut self, bob_in_person: bool) -> String {
        let invite = invite(&mut self.alice);
        self.alice.poll_session(&invite.session_id).unwrap();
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
        self.poll(peer, session_id).transport
    }

    /// What `peer`'s chat screen reads: whether the chat goes through Tor
    /// only.
    pub fn anonymous(&mut self, peer: &str, session_id: &str) -> bool {
        self.poll(peer, session_id).anonymous
    }

    fn poll(&mut self, peer: &str, session_id: &str) -> SessionSnapshot {
        let runtime = if peer == ALICE_ID {
            &mut self.alice
        } else {
            &mut self.bob
        };
        runtime.poll_session(session_id).unwrap()
    }
}

/// `peer`'s runtime, routed over both nets on the pair's clock and, when
/// the pair has them, on its store. Only Alice's settings are the test's.
fn routed(
    direct: &Arc<MemoryNet>,
    tor: &Arc<MemoryNet>,
    peer: &str,
    alice_settings: &Arc<AnonymitySettings>,
    now: &Arc<Mutex<Instant>>,
    stores: Option<&[Arc<Persistence>; 2]>,
) -> PrivateDmRuntime {
    let clock = Arc::clone(now);
    let settings = match peer {
        ALICE_ID => Arc::clone(alice_settings),
        _ => AnonymitySettings::new(false),
    };
    let transport = RoutedDmTransport::with_clock(
        direct.endpoint(peer),
        tor.endpoint(peer),
        settings,
        Arc::new(move || *clock.lock().unwrap()),
    );
    let store = stores.map(|[alice, bob]| match peer {
        ALICE_ID => Arc::clone(alice),
        _ => Arc::clone(bob),
    });
    PrivateDmRuntime::with_transport(transport, temp_store(), store)
}

pub(crate) fn exchange(pair: &mut Pair, session_id: &str, body: &str) {
    pair.alice
        .send_message(session_id, body.to_string())
        .expect("a text never fails to queue");
    pair.bob.poll_session(session_id).unwrap();
    assert!(bodies_from(&mut pair.bob, session_id, "Alice").contains(&body.to_string()));
}
