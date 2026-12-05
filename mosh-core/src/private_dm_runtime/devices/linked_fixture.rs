//! Two linked devices of Alice and Bob's one, each a whole runtime on the
//! routed transport over two in-memory nets: `direct` for Moss, `tor` for
//! Tor, where a peer is reached only at an onion its runtime learned. The
//! clock moves 2.5 s a step, so the device pump runs every step.
use super::super::state_tests::{connect, invite};
use super::super::*;
use crate::device_link::{identity::DeviceIdentity, test_support::link_accounts};
use crate::private_dm_runtime::tests::temp_store;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

const STEP_MS: u64 = 2_500;

pub(in crate::private_dm_runtime) struct Device {
    pub runtime: PrivateDmRuntime,
    pub account: String,
    pub store: Arc<Persistence>,
}

pub(in crate::private_dm_runtime) struct Linked {
    pub direct: Arc<MemoryNet>,
    tor: Arc<MemoryNet>,
    pub alice: Device,
    pub alice2: Device,
    pub bob: Device,
    now: u64,
    _dir: TempDirectory,
}

fn device(direct: &Arc<MemoryNet>, tor: &Arc<MemoryNet>, dir: &TempDirectory, seed: u8) -> Device {
    let path = dir.path().join(format!("store-{seed}"));
    let store = Arc::new(Persistence::open_with_dek(&path, [seed; 32]).unwrap());
    let (runtime, account) = runtime(direct, tor, seed, store.clone());
    Device {
        runtime,
        account,
        store,
    }
}

/// The runtime of the device `seed` on `store`, and its account.
fn runtime(
    direct: &Arc<MemoryNet>,
    tor: &Arc<MemoryNet>,
    seed: u8,
    store: Arc<Persistence>,
) -> (PrivateDmRuntime, String) {
    let node = direct.authenticated_endpoint(&SigningKey::from_bytes(&[seed; 32]));
    let account = node.local_account().unwrap().into_string();
    let settings = AnonymitySettings::new(false);
    let routed = RoutedDmTransport::new(node.clone(), tor.endpoint(&account), settings);
    let runtime = PrivateDmRuntime::with_device_node(routed, temp_store(), store, node);
    (runtime, account)
}

impl Linked {
    /// Alice's two devices are linked and reach each other directly; Bob
    /// reaches each of them only through Tor until a chat is trusted.
    pub fn new(name: &str) -> Self {
        let dir = TempDirectory::new(name);
        let direct = MemoryNet::new();
        let tor = MemoryNet::onion_net();
        let [alice, alice2, bob] = [1, 2, 3].map(|seed| device(&direct, &tor, &dir, seed));
        let identity =
            |device: &Device| DeviceIdentity::open(device.store.clone(), &device.account).unwrap();
        link_accounts(identity(&alice), identity(&alice2));
        direct.link_both(&alice.account, &alice2.account, PeerTransport::Direct);
        for (a, b) in [(&alice, &alice2), (&alice, &bob), (&alice2, &bob)] {
            tor.link_both(&a.account, &b.account, PeerTransport::Direct);
        }
        Self {
            direct,
            tor,
            alice,
            alice2,
            bob,
            now: now_ms(),
            _dir: dir,
        }
    }

    /// Alice's linked device starts again from its store.
    pub fn restart_alice2(&mut self) {
        let store = self.alice2.store.clone();
        let (mut runtime, _) = runtime(&self.direct, &self.tor, 2, store);
        runtime.rehydrate();
        self.alice2.runtime = runtime;
    }

    pub fn devices(&mut self) -> [&mut Device; 3] {
        [&mut self.alice, &mut self.alice2, &mut self.bob]
    }

    /// One service step of every device, `rounds` times.
    pub fn step(&mut self, rounds: usize) {
        for _ in 0..rounds {
            self.now += STEP_MS;
            let now = self.now;
            for device in self.devices() {
                device.runtime.drain_inbound_at(now);
            }
        }
    }

    /// Alice invites Bob by link; `trusted` chats are trusted on both
    /// sides and reach each other directly. Returns once Alice's linked
    /// device holds the chat too.
    pub fn chat(&mut self, trusted: bool) -> String {
        let session = self.handshake(trusted);
        self.step_until("Alice's linked device joins the chat", |linked| {
            Self::members(&linked.alice2, &session) > 2
        });
        session
    }

    /// Alice and Bob connect a chat Alice's linked device does not hold yet.
    pub fn handshake(&mut self, trusted: bool) -> String {
        if trusted {
            for (a, b) in [(&self.alice, &self.bob), (&self.alice2, &self.bob)] {
                self.direct
                    .link_both(&a.account, &b.account, PeerTransport::Direct);
            }
        }
        let invite = invite(&mut self.alice.runtime);
        let session = invite.session_id.clone();
        if trusted {
            self.alice
                .runtime
                .set_contact_trusted(&session, true)
                .unwrap();
        }
        // Her service step brings Tor up for the handshake.
        self.alice.runtime.poll_session(&session).unwrap();
        self.bob
            .runtime
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite.invite_uri,
                display_name: "Bob".to_string(),
                listen_port: 0,
                static_peer: None,
                in_person: trusted,
            })
            .unwrap();
        connect(&mut self.alice.runtime, &mut self.bob.runtime, &session);
        session
    }

    /// Steps every device until `done`, or fails naming `what` never came.
    pub fn step_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..40 {
            if done(self) {
                return;
            }
            self.step(1);
        }
        panic!("never came: {what}");
    }

    /// How many MLS clients `device`'s copy of `session` holds.
    pub fn members(device: &Device, session: &str) -> usize {
        device
            .runtime
            .sessions
            .get(session)
            .map_or(0, |copy| copy.crypto.member_count())
    }

    /// The bodies `device` shows in `session`.
    pub fn bodies(device: &mut Device, session: &str) -> Vec<String> {
        device
            .runtime
            .poll_session(session)
            .unwrap()
            .messages
            .iter()
            .map(|message| message.body.clone())
            .collect()
    }
}
