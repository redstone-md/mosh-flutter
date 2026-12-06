//! Linked devices of Alice and two contacts of hers, each a whole runtime
//! on the routed transport over two in-memory nets: `direct` for Moss,
//! `tor` for Tor, where a peer is reached only at an onion its runtime
//! learned. Alice's phone and laptop are linked from the start; a tablet
//! links on request. The clock moves 2.5 s a step, so the device pump runs
//! every step.
use super::super::state_tests::{connect, invite};
use super::super::*;
use crate::device_link::roster::DeviceRoster;
use crate::device_link::{identity::DeviceIdentity, test_support::link_accounts};
use crate::private_dm_runtime::tests::temp_store;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;
use std::collections::HashSet;

const STEP_MS: u64 = 2_500;
const TABLET: u8 = 5;

pub(in crate::private_dm_runtime) struct Device {
    pub runtime: PrivateDmRuntime,
    pub account: String,
    pub store: Arc<Persistence>,
    seed: u8,
}

/// A contact of Alice's.
#[derive(Clone, Copy)]
pub(in crate::private_dm_runtime) enum Contact {
    Bob,
    Carol,
}

pub(in crate::private_dm_runtime) struct Linked {
    pub direct: Arc<MemoryNet>,
    pub tor: Arc<MemoryNet>,
    pub alice: Device,
    pub alice2: Device,
    pub bob: Device,
    pub carol: Device,
    pub tablet: Option<Device>,
    now: u64,
    dir: TempDirectory,
}

fn device(direct: &Arc<MemoryNet>, tor: &Arc<MemoryNet>, dir: &TempDirectory, seed: u8) -> Device {
    let path = dir.path().join(format!("store-{seed}"));
    let store = Arc::new(Persistence::open_with_dek(&path, [seed; 32]).unwrap());
    let (runtime, account) = runtime(direct, tor, seed, store.clone());
    Device {
        runtime,
        account,
        store,
        seed,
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

impl Device {
    /// How many MLS clients this device's copy of `session` holds.
    pub fn members(&self, session: &str) -> usize {
        self.runtime
            .sessions
            .get(session)
            .map_or(0, |copy| copy.crypto.member_count())
    }

    /// The bodies this device shows in `session`.
    pub fn bodies(&mut self, session: &str) -> Vec<String> {
        self.runtime
            .poll_session(session)
            .unwrap()
            .messages
            .iter()
            .map(|message| message.body.clone())
            .collect()
    }

    /// Whether this device sends `session` through Tor only.
    pub fn anonymous(&mut self, session: &str) -> bool {
        self.runtime.poll_session(session).unwrap().anonymous
    }
}

fn identity(device: &Device) -> DeviceIdentity {
    DeviceIdentity::open(device.store.clone(), &device.account).unwrap()
}

/// `device` takes `roster`, as if it had arrived.
fn store_roster(device: &Device, roster: &DeviceRoster) {
    let mut identity = identity(device);
    identity.record.roster = roster.clone();
    let record = serde_json::to_vec(&identity.record).unwrap();
    device.store.put_device_link(&record).unwrap();
}

impl Linked {
    /// Alice's two devices are linked and reach each other directly; a
    /// contact reaches each of them only through Tor until a chat with it
    /// is trusted.
    pub fn new(name: &str) -> Self {
        let dir = TempDirectory::new(name);
        let direct = MemoryNet::new();
        let tor = MemoryNet::onion_net();
        let [alice, alice2, bob, carol] =
            [1, 2, 3, 4].map(|seed| device(&direct, &tor, &dir, seed));
        link_accounts(identity(&alice), identity(&alice2));
        direct.link_both(&alice.account, &alice2.account, PeerTransport::Direct);
        let all = [&alice, &alice2, &bob, &carol];
        for (index, a) in all.iter().enumerate() {
            for b in &all[index + 1..] {
                tor.link_both(&a.account, &b.account, PeerTransport::Direct);
            }
        }
        Self {
            direct,
            tor,
            alice,
            alice2,
            bob,
            carol,
            tablet: None,
            now: now_ms(),
            dir,
        }
    }

    /// Alice's phone links a tablet, which reaches her other devices
    /// directly and everyone through Tor.
    pub fn link_tablet(&mut self) {
        let tablet = device(&self.direct, &self.tor, &self.dir, TABLET);
        let phone = identity(&self.alice);
        let roster = phone
            .roster()
            .extend(identity(&tablet).device().clone(), &phone.key())
            .unwrap();
        for device in [&self.alice, &self.alice2, &self.bob, &self.carol] {
            let reach = PeerTransport::Direct;
            if device.seed <= 2 {
                self.direct
                    .link_both(&device.account, &tablet.account, reach);
            }
            self.tor.link_both(&device.account, &tablet.account, reach);
        }
        self.tablet = Some(tablet);
        self.install_roster(&roster);
    }

    /// Alice's phone revokes her laptop and links it again: it keeps its
    /// device key and store, and joins the roster anew.
    pub fn relink_alice2(&mut self) {
        let phone = identity(&self.alice);
        let laptop = identity(&self.alice2).device().clone();
        let revoked = phone
            .roster()
            .revoke(&laptop.device_id, &phone.key())
            .unwrap();
        self.install_roster(&revoked);
        self.step(1);
        let relinked = revoked.extend(laptop, &phone.key()).unwrap();
        self.install_roster(&relinked);
    }

    /// Alice's phone revokes her laptop, and only the tablet has heard so.
    pub fn revoke_alice2_on_tablet(&self) {
        let phone = identity(&self.alice);
        let laptop = identity(&self.alice2).device().device_id.clone();
        let revoked = phone.roster().revoke(&laptop, &phone.key()).unwrap();
        store_roster(self.tablet.as_ref().unwrap(), &revoked);
    }

    /// Every device of Alice's takes `roster`, as if it had arrived.
    fn install_roster(&self, roster: &DeviceRoster) {
        let alice = [Some(&self.alice), Some(&self.alice2), self.tablet.as_ref()];
        for device in alice.into_iter().flatten() {
            store_roster(device, roster);
        }
    }

    /// Alice's laptop starts again from its store.
    pub fn restart_alice2(&mut self) {
        Self::restart(&self.direct, &self.tor, &mut self.alice2);
    }

    /// Alice's phone starts again from its store.
    pub fn restart_alice(&mut self) {
        Self::restart(&self.direct, &self.tor, &mut self.alice);
    }

    fn restart(direct: &Arc<MemoryNet>, tor: &Arc<MemoryNet>, device: &mut Device) {
        let (mut runtime, _) = runtime(direct, tor, device.seed, device.store.clone());
        runtime.rehydrate();
        device.runtime = runtime;
    }

    pub fn devices(&mut self) -> Vec<&mut Device> {
        let mut devices = vec![
            &mut self.alice,
            &mut self.alice2,
            &mut self.bob,
            &mut self.carol,
        ];
        devices.extend(self.tablet.as_mut());
        devices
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
            linked.alice2.members(&session) > 2
        });
        session
    }

    /// Alice and Bob connect a chat Alice's linked device does not hold yet.
    pub fn handshake(&mut self, trusted: bool) -> String {
        self.handshake_with(Contact::Bob, trusted)
    }

    /// Alice and `contact` connect a chat her linked devices do not hold
    /// yet; a `trusted` one reaches every device of hers directly.
    pub fn handshake_with(&mut self, contact: Contact, trusted: bool) -> String {
        let (alice, peer, name) = match contact {
            Contact::Bob => (&mut self.alice, &mut self.bob, "Bob"),
            Contact::Carol => (&mut self.alice, &mut self.carol, "Carol"),
        };
        if trusted {
            let own = [Some(&*alice), Some(&self.alice2), self.tablet.as_ref()];
            for device in own.into_iter().flatten() {
                (self.direct).link_both(&device.account, &peer.account, PeerTransport::Direct);
            }
        }
        let invite = invite(&mut alice.runtime);
        let session = invite.session_id.clone();
        if trusted {
            alice.runtime.set_contact_trusted(&session, true).unwrap();
        }
        // Her service step brings Tor up for the handshake.
        alice.runtime.poll_session(&session).unwrap();
        peer.runtime
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite.invite_uri,
                display_name: name.to_string(),
                listen_port: 0,
                static_peer: None,
                in_person: trusted,
            })
            .unwrap();
        connect(&mut alice.runtime, &mut peer.runtime, &session);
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

    /// Every room `device` ever opened on Moss.
    pub fn rooms_on_moss(&self, device: &Device) -> HashSet<String> {
        (self.direct.rooms_opened(&device.account).into_iter()).collect()
    }
}
