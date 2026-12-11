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
mod chat_rooms;
mod chats;
mod devices;
mod members;
#[cfg(test)]
mod own_devices_tests;
mod policy;
mod route_policy;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use super::{
    CallPackets, CallPathControl, CallPaths, ContactRoutes, Counterpart, DmTransport, FastTokens,
    NodeAddressing, PeerTransport, PublishError, RoutePolicy,
};
use crate::account_id::AccountId;
use crate::conversation::mesh::MeshInfo;
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
use policy::{OpenRoom, Party, Policy, Route};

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

/// A room frame as a directed stream carries it to one peer.
fn framed(channel: &str, payload: &[u8]) -> Result<Vec<u8>, PublishError> {
    crate::stream_transport::frame_for_channel(channel, payload)
        .ok_or_else(|| PublishError::Other("could not frame the payload".to_string()))
}

pub struct RoutedDmTransport {
    direct: Arc<dyn DmTransport>,
    tor: Arc<dyn DmTransport>,
    settings: Arc<AnonymitySettings>,
    policy: Mutex<Policy>,
    /// Held while a room follows its route, so a route judged before a
    /// change of trust never opens the room after the change took it off.
    reconciling: Mutex<()>,
    clock: Clock,
    calls: CallPaths,
    /// This transport, for the node move a call leaves to another thread.
    this: Weak<Self>,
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
        Arc::new_cyclic(|this| Self {
            calls: CallPaths::new(direct.call_onion(), tokens, Arc::clone(&clock)),
            direct,
            tor,
            settings,
            policy: Mutex::new(Policy::default()),
            reconciling: Mutex::new(()),
            clock,
            this: this.clone(),
        })
    }

    fn policy(&self) -> std::sync::MutexGuard<'_, Policy> {
        self.policy
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// One room follows its route at a time. Never held across a call
    /// that reconciles again.
    fn reconciling(&self) -> std::sync::MutexGuard<'_, ()> {
        self.reconciling
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn room_route(&self, room: &str) -> Route {
        self.policy()
            .room_route(room, self.settings.always_anonymous())
    }

    /// Whether some chat, group or org here needs Tor running now.
    pub(crate) fn any_needs_tor(&self) -> bool {
        let anonymous = self.settings.always_anonymous();
        self.policy()
            .any_needs_tor(anonymous, (self.clock)(), TRUSTED_GRACE)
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

    /// How `peer` is reachable on its route: Tor only, or the direct path
    /// as `direct` reads it, with Tor where that has none.
    fn reach_on_route(
        &self,
        peer: &AccountId,
        direct: impl FnOnce() -> PeerTransport,
    ) -> PeerTransport {
        match self.account_route(peer) {
            Route::Tor => self.tor_reach(peer),
            Route::Direct => match direct() {
                PeerTransport::None => self.tor_reach(peer),
                reach => reach,
            },
        }
    }

    /// Sends to `peer` on its route: over Tor only, or directly with Tor
    /// as the fallback.
    fn send_on_route(
        &self,
        peer: &AccountId,
        send: impl Fn(&dyn DmTransport) -> Result<(), String>,
    ) -> Result<(), String> {
        match self.account_route(peer) {
            Route::Tor => send(self.tor.as_ref()),
            Route::Direct => send(self.direct.as_ref()).or_else(|_| send(self.tor.as_ref())),
        }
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
        self.policy().room_mut(room).open = Some(open);
        self.reconcile(room);
        Ok(())
    }

    fn close_room(&self, room: &str, channels: &[String], label: &str) {
        self.close_chat(room, channels, label);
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
        match self.publish_chat_on_moss(room, channel, payload) {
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
            Route::Direct => {
                let name =
                    (self.policy().room_mut_existing(room)).and_then(|state| state.on_moss.clone());
                name.map_or(Ok(()), |name| {
                    self.direct.set_room_known_peers(&name, peers)
                })
            }
            Route::Tor => Ok(()),
        }
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport {
        self.reach_on_route(peer, || self.direct.reach(peer))
    }

    /// Only a peer reached through Tor: one heard over Moss may run no Tor.
    fn peer_heard(&self, peer: &AccountId) {
        if self.account_route(peer) == Route::Tor {
            self.tor.peer_heard(peer);
        }
    }

    fn reach_in(&self, peer: &AccountId, info: &MeshInfo) -> PeerTransport {
        self.reach_on_route(peer, || self.direct.reach_in(peer, info))
    }

    fn note_counterpart(&self, room: &str, counterpart: &Counterpart) {
        let changed =
            (self.policy().room_mut(room)).describe(Party::Counterpart(counterpart.clone()));
        if changed {
            self.tor.note_counterpart(room, counterpart);
        }
        self.reconcile(room);
        if changed {
            self.follow_contact(room);
        }
    }

    fn local_onion(&self) -> Option<OnionAddress> {
        self.tor.local_onion()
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
        self.send_on_route(peer, |via| via.send_to_peer_stream(peer, payload))
    }

    fn send_to_peer_frame(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        self.send_on_route(peer, |via| via.send_to_peer_frame(peer, payload))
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

    fn route_policy(&self) -> Option<&dyn RoutePolicy> {
        Some(self)
    }

    fn node_addressing(&self) -> Option<&dyn NodeAddressing> {
        Some(self)
    }

    fn call_packets(&self) -> Option<&dyn CallPackets> {
        Some(self)
    }

    fn call_paths(&self) -> Option<&dyn CallPathControl> {
        Some(self)
    }
}
