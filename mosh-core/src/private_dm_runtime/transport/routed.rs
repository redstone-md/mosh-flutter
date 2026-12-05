//! The DM transport the app runs: Moss and Tor behind one route policy
//! (MOSH-175).
//!
//! A session still talks to one [`DmTransport`] and never learns the path.
//! Before each outbound frame it describes its counterpart
//! ([`DmTransport::note_counterpart`]); the policy turns that, and the
//! "always anonymous" setting, into a route. An anonymous room never touches
//! Moss: it is not opened there, nothing is published or dialled, and its
//! room frames go to the counterpart's onion instead. When Tor has no
//! stream, the frame is refused as "no peers", so a text stays queued.
//! A trusted counterpart uses Moss and falls back to Tor when Moss has no
//! path, because trust is one-sided: the other side may still hide from us.
//! A group describes its members instead (`members.rs`, MOSH-178).

mod calls;
mod devices;
mod members;
#[cfg(test)]
mod own_devices_tests;
mod policy;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{
    CallPathControl, CallPaths, ContactRoutes, Counterpart, DmTransport, FastTokens, PeerTransport,
    PublishError, RoomMember, RoomMembers,
};
use crate::account_id::AccountId;
use crate::conversation::mesh::MeshInfo;
use crate::moss_ffi::MossReceivedMessage;
use crate::node_addresses::NodeAddress;
use crate::onion_address::OnionAddress;
use policy::{OpenRoom, Policy, Route};

/// The "always anonymous" switch and the maximum call mode, shared with the
/// API that flips them.
#[derive(Debug, Default)]
pub struct AnonymitySettings {
    always_anonymous: AtomicBool,
    max_calls: AtomicBool,
}

impl AnonymitySettings {
    pub fn new(always_anonymous: bool) -> Arc<Self> {
        Arc::new(Self {
            always_anonymous: AtomicBool::new(always_anonymous),
            max_calls: AtomicBool::default(),
        })
    }

    pub fn always_anonymous(&self) -> bool {
        self.always_anonymous.load(Ordering::Relaxed)
    }

    /// Takes effect for each conversation on its next frame or tick.
    pub fn set_always_anonymous(&self, enabled: bool) {
        self.always_anonymous.store(enabled, Ordering::Relaxed);
    }
}

/// Where the route policy reads the time, so a test can move it.
pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// How long a trusted counterpart may stay silent on Moss before Tor is
/// brought up for it: a Moss session to a peer that is online forms well
/// within this.
const TRUSTED_GRACE: Duration = Duration::from_secs(30);

const NO_TOR_STREAM: &str = "no tor stream to the counterpart yet";

pub struct RoutedDmTransport {
    direct: Arc<dyn DmTransport>,
    tor: Arc<dyn DmTransport>,
    settings: Arc<AnonymitySettings>,
    policy: Mutex<Policy>,
    clock: Clock,
    calls: CallPaths,
}

impl RoutedDmTransport {
    pub fn new(
        direct: Arc<dyn DmTransport>,
        tor: Arc<dyn DmTransport>,
        settings: Arc<AnonymitySettings>,
    ) -> Arc<Self> {
        Self::with_clock(direct, tor, settings, Arc::new(Instant::now))
    }

    pub fn with_clock(
        direct: Arc<dyn DmTransport>,
        tor: Arc<dyn DmTransport>,
        settings: Arc<AnonymitySettings>,
        clock: Clock,
    ) -> Arc<Self> {
        let tokens = Arc::new(crate::plus::global::DeviceFastTokens);
        Self::with_tokens(direct, tor, settings, clock, tokens)
    }

    /// A transport whose calls pay fast relays with `tokens` (MOSH-180).
    pub(crate) fn with_tokens(
        direct: Arc<dyn DmTransport>,
        tor: Arc<dyn DmTransport>,
        settings: Arc<AnonymitySettings>,
        clock: Clock,
        tokens: Arc<dyn FastTokens>,
    ) -> Arc<Self> {
        Arc::new(Self {
            calls: CallPaths::new(direct.call_onion(), tokens),
            direct,
            tor,
            settings,
            policy: Mutex::new(Policy::default()),
            clock,
        })
    }

    fn policy(&self) -> std::sync::MutexGuard<'_, Policy> {
        self.policy
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn room_route(&self, room: &str) -> Route {
        self.policy()
            .room_route(room, self.settings.always_anonymous())
    }

    fn account_route(&self, account: &AccountId) -> Route {
        self.policy()
            .account_route(account, self.settings.always_anonymous())
    }

    fn tor_reach(&self, peer: &AccountId) -> PeerTransport {
        match self.tor.reach(peer) {
            PeerTransport::None => PeerTransport::None,
            _ => PeerTransport::Tor,
        }
    }

    /// A room frame, carried to the room's counterpart over Tor.
    fn publish_over_tor(
        &self,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let no_stream = || PublishError::NoPeers(NO_TOR_STREAM.to_string());
        let peer = self
            .policy()
            .counterpart_account(room)
            .ok_or_else(no_stream)?;
        if self.tor_reach(&peer) == PeerTransport::None {
            return Err(no_stream());
        }
        let frame = crate::stream_transport::frame_for_channel(channel, payload)
            .ok_or_else(|| PublishError::Other("could not frame the payload".to_string()))?;
        self.tor
            .send_to_peer_frame(&peer, &frame)
            .map_err(PublishError::NoPeers)
    }

    /// Opens or closes `room` on Moss to match its route, and asks the
    /// path the route allows to reach the counterpart.
    fn reconcile(&self, room: &str) {
        if self.has_members(room) {
            self.reconcile_members(room);
            return;
        }
        let route = self.room_route(room);
        if self
            .policy()
            .needs_tor(room, route, (self.clock)(), TRUSTED_GRACE)
        {
            self.tor.demand();
        }
        let (open, on_moss, peer) = {
            let mut policy = self.policy();
            let peer = policy.counterpart_account(room);
            let Some(state) = policy.room_mut_existing(room) else {
                return;
            };
            let request = peer.clone().map(|peer| (route, peer));
            let ask = request.is_some() && state.asked != request;
            if ask {
                state.asked = request;
            }
            (state.open.clone(), state.on_moss, peer.filter(|_| ask))
        };
        if let Some(peer) = &peer {
            if route == Route::Direct {
                let _ = self.direct.connect_peer(peer);
            }
            if self.tor.connect_peer(peer).is_err() {
                // No onion yet: ask again once the session learns one.
                self.policy().room_mut(room).asked = None;
            }
        }
        match (route, open, on_moss) {
            (Route::Direct, Some(open), false) => {
                if self.open_on_moss(room, &open).is_ok() {
                    self.policy().room_mut(room).on_moss = true;
                }
            }
            (Route::Tor, Some(open), true) => {
                self.direct.close_room(room, &open.channels, "anonymous");
                self.policy().room_mut(room).on_moss = false;
            }
            _ => {}
        }
    }

    fn open_on_moss(&self, room: &str, open: &OpenRoom) -> Result<(), String> {
        self.direct.open_room(
            room,
            &open.channels,
            open.listen_port,
            open.static_peer.clone(),
        )
    }
}

impl DmTransport for RoutedDmTransport {
    fn open_room(
        &self,
        room: &str,
        channels: &[String],
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<(), String> {
        let open = OpenRoom {
            channels: channels.to_vec(),
            listen_port,
            static_peer,
        };
        self.policy().room_mut(room).open = Some(open.clone());
        if self.room_route(room) == Route::Direct {
            self.open_on_moss(room, &open)?;
            self.policy().room_mut(room).on_moss = true;
        }
        Ok(())
    }

    fn close_room(&self, room: &str, channels: &[String], label: &str) {
        let state = self.policy().remove_room(room);
        if state.is_some_and(|state| state.on_moss) {
            self.direct.close_room(room, channels, label);
        }
    }

    fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> Result<(), PublishError> {
        if crate::contact_address::is_contact_channel(channel) {
            return self.tor.publish(room, channel, payload);
        }
        if self.has_members(room) {
            return self.publish_to_members(room, channel, payload);
        }
        if self.room_route(room) == Route::Tor {
            return self.publish_over_tor(room, channel, payload);
        }
        match self.direct.publish(room, channel, payload) {
            Err(PublishError::NoPeers(error)) => {
                self.tor.demand();
                self.publish_over_tor(room, channel, payload)
                    .map_err(|_| PublishError::NoPeers(error))
            }
            sent => sent,
        }
    }

    fn connect_peer(&self, peer: &AccountId) -> Result<(), String> {
        match self.account_route(peer) {
            Route::Tor => self.tor.connect_peer(peer),
            Route::Direct => {
                let _ = self.tor.connect_peer(peer);
                self.direct.connect_peer(peer)
            }
        }
    }

    fn set_room_known_peers(&self, room: &str, peers: &[AccountId]) -> Result<(), String> {
        match self.room_route(room) {
            Route::Direct => self.direct.set_room_known_peers(room, peers),
            Route::Tor => Ok(()),
        }
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport {
        match self.account_route(peer) {
            Route::Tor => self.tor_reach(peer),
            Route::Direct => match self.direct.reach(peer) {
                PeerTransport::None => self.tor_reach(peer),
                reach => reach,
            },
        }
    }

    fn reach_in(&self, peer: &AccountId, info: &MeshInfo) -> PeerTransport {
        match self.account_route(peer) {
            Route::Tor => self.tor_reach(peer),
            Route::Direct => match self.direct.reach_in(peer, info) {
                PeerTransport::None => self.tor_reach(peer),
                reach => reach,
            },
        }
    }

    fn tor_only(&self, room: &str) -> bool {
        self.room_route(room) == Route::Tor
    }

    fn note_counterpart(&self, room: &str, counterpart: &Counterpart) {
        let changed = {
            let mut policy = self.policy();
            let state = policy.room_mut(room);
            let changed = state.counterpart.as_ref() != Some(counterpart);
            state.counterpart = Some(counterpart.clone());
            changed
        };
        if changed {
            self.tor.note_counterpart(room, counterpart);
        }
        self.reconcile(room);
    }

    fn note_members(&self, room: &str, members: &RoomMembers) {
        self.describe_members(room, members);
    }

    fn note_device_onions(&self, room: &str, devices: &[RoomMember]) {
        self.learn_device_onions(room, devices);
    }

    fn note_own_devices(&self, devices: &[AccountId]) {
        self.follow_own_devices(devices);
    }

    fn local_onion(&self) -> Option<OnionAddress> {
        self.tor.local_onion()
    }

    /// "Always anonymous" tells no one where the node runs.
    fn local_address(&self) -> Option<NodeAddress> {
        if self.settings.always_anonymous() {
            return None;
        }
        self.direct.local_address()
    }

    fn learn_address(&self, account: &AccountId, address: NodeAddress) -> bool {
        self.direct.learn_address(account, address)
    }

    /// Every room first follows its route, so a room the route no longer
    /// allows on Moss is left before the new node announces itself there.
    fn rotate_address(&self) {
        let rooms = self.policy().room_ids();
        for room in rooms {
            self.reconcile(&room);
        }
        self.direct.rotate_address();
    }

    /// A contact address lives on Tor only: neither its owner nor an
    /// opener ever shows the other its IP.
    fn contact_routes(&self) -> Option<&dyn ContactRoutes> {
        self.tor.contact_routes()
    }

    fn sign_as_installation(
        &self,
        context: &crate::org_envelope::OrgContext,
        payload: &[u8],
    ) -> Result<crate::org_envelope::OrgSigned, String> {
        self.direct.sign_as_installation(context, payload)
    }

    fn local_account(&self) -> Option<AccountId> {
        self.direct.local_account()
    }

    fn authenticate_invite(
        &self,
        invite: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<String, String> {
        self.direct.authenticate_invite(invite, crypto)
    }

    fn authenticate_key_package(
        &self,
        payload: &[u8],
        mesh: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<Option<String>, String> {
        self.direct.authenticate_key_package(payload, mesh, crypto)
    }

    fn mesh_info(&self) -> Option<MeshInfo> {
        self.direct.mesh_info()
    }

    fn send_to_peer_stream(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        match self.account_route(peer) {
            Route::Tor => self.tor.send_to_peer_stream(peer, payload),
            Route::Direct => self
                .direct
                .send_to_peer_stream(peer, payload)
                .or_else(|_| self.tor.send_to_peer_stream(peer, payload)),
        }
    }

    fn send_to_peer_frame(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        match self.account_route(peer) {
            Route::Tor => self.tor.send_to_peer_frame(peer, payload),
            Route::Direct => self
                .direct
                .send_to_peer_frame(peer, payload)
                .or_else(|_| self.tor.send_to_peer_frame(peer, payload)),
        }
    }

    fn drain(&self) -> Vec<MossReceivedMessage> {
        let mut frames = self.direct.drain();
        if !frames.is_empty() {
            let mut policy = self.policy();
            for frame in &frames {
                policy.heard_directly(&frame.channel);
            }
        }
        frames.extend(self.tor.drain());
        frames
    }

    fn demand(&self) {
        self.tor.demand();
    }

    fn enable_call_packets(&self) -> Result<(), String> {
        self.direct.enable_call_packets()
    }

    /// Call media to an anonymous contact goes over the Moss onion, never
    /// direct unless both users agreed (`calls.rs`).
    fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let direct_allowed = self.account_route(peer) == Route::Direct;
        self.calls.send(peer, packet, &*self.direct, direct_allowed)
    }

    fn drain_call_packets(&self) -> Vec<MossReceivedMessage> {
        self.direct.drain_call_packets()
    }

    fn call_paths(&self) -> Option<&dyn CallPathControl> {
        Some(self)
    }
}
