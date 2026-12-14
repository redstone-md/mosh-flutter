//! The anonymous DM transport: arti embedded in the core (MOSH-175).
//!
//! The installation hosts one onion service and reaches a counterpart by its
//! onion address. Neither side ever learns the other's IP. Every frame goes
//! to one peer over a Tor stream as a length-prefixed directed frame (the
//! same framing the Moss stream carrier uses), so the runtime sees ordinary
//! DM channels. Rooms do not exist here: `publish` refuses, and the route
//! policy in front of this transport carries a room frame to its counterpart
//! instead. Contact addresses are onion services of their own (`routes`).
//!
//! Tor runs only on demand (`engine`), and its onion addresses are known
//! without it, so an invitation can carry one while Tor is down.
//!
//! The trait is synchronous and runs under the runtime's lock, while a Tor
//! connect takes seconds. So nothing here blocks: `connect_peer` starts a
//! dialer that keeps one stream per peer open on the transport's own tokio
//! runtime, `reach` reports whether that stream is up right now, and a send
//! only queues the frame on it.

mod bridges;
mod dialing;
mod engine;
mod framing;
mod keys;
mod links;
#[cfg(debug_assertions)]
mod loopback;
mod network;
mod obfuscation;
mod routes;
mod service;
pub mod status;
mod tunnel;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::{ContactRoutes, Counterpart, DmTransport, PeerTransport, PublishError};
use crate::account_id::AccountId;
use crate::contact_address::ContactAddressError;
use crate::conversation::mesh::MeshInfo;
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
pub use bridges::transports as bridge_transports;
pub use status::{TorPhase, TorStatus};

/// Where arti keeps its state (guards, the onion service keys) and its
/// directory cache. Both persist, so a restart keeps the same .onion and
/// bootstraps warm.
#[derive(Debug, Clone)]
pub struct TorDirs {
    pub state: PathBuf,
    pub cache: PathBuf,
}

impl TorDirs {
    /// The app's own Tor dirs inside its private data dir.
    pub fn under(data_dir: &Path) -> Self {
        Self {
            state: data_dir.join("tor").join("state"),
            cache: data_dir.join("tor").join("cache"),
        }
    }
}

/// Frames waiting for the runtime's next drain. Inbound streams are
/// unauthenticated, so a stranger who knows the address can fill it; past
/// this the newest frames are dropped and MLS retries recover the rest.
const INBOX_CAP: usize = 512;

/// State the transport shares with its tasks. It outlives the engine.
pub(super) struct Shared {
    status: status::Reported,
    network: Mutex<Option<Arc<dyn network::Network>>>,
    inbox: Mutex<Vec<MossReceivedMessage>>,
    links: links::Links,
    routes: routes::Routes,
}

impl Shared {
    fn new() -> Self {
        Self {
            status: status::Reported::new(),
            network: Mutex::new(None),
            inbox: Mutex::new(Vec::new()),
            links: links::Links::default(),
            routes: routes::Routes::default(),
        }
    }

    pub(super) fn set_status(&self, status: TorStatus) {
        self.status.set(status);
    }

    pub(super) fn status(&self) -> TorStatus {
        self.status.get()
    }

    /// The network Tor runs on, while the engine runs.
    fn network(&self) -> Option<Arc<dyn network::Network>> {
        lock(&self.network).clone()
    }

    /// Files one inbound frame. A DM session's own channels wait for the
    /// next drain; a group's or an org's go where Moss files a room frame,
    /// since a group or org with a stranger in it reaches each member here
    /// (ADR 0059). Device and contact frames never arrive on the DM service.
    pub(super) fn file(&self, frame: &[u8]) {
        let Some(message) = crate::stream_transport::framed_message(frame) else {
            return;
        };
        if crate::private_group_runtime::is_group_channel(&message.channel)
            || crate::org_runtime::is_org_channel(&message.channel)
        {
            crate::inbox::deliver(message);
            return;
        }
        if crate::private_group_runtime::is_history_channel(&message.channel) {
            crate::conversation::recovery::transport::offer_from_tor(&message.payload);
            return;
        }
        if super::super::wire::channel_session_id(&message.channel).is_none() {
            return;
        }
        let mut inbox = lock(&self.inbox);
        if inbox.len() < INBOX_CAP {
            inbox.push(message);
        }
    }

    /// A fresh engine dials every peer and route asked for before.
    fn redial(self: &Arc<Self>, runtime: &tokio::runtime::Handle) {
        for peer in self.links.wanted() {
            runtime.spawn(links::dial(Arc::downgrade(self), peer));
        }
        for room in self.routes.joined() {
            routes::keep_dialing(self, runtime, &room);
        }
    }

    /// The engine stopped and took arti, its services and streams along.
    fn stopped(&self) {
        *lock(&self.network) = None;
        self.links.stopped();
        self.routes.stopped();
        self.set_status(TorStatus::of(TorPhase::Idle));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

pub struct TorDmTransport {
    dirs: TorDirs,
    shared: Arc<Shared>,
    engine: Arc<engine::Engine>,
    onion: OnceLock<OnionAddress>,
}

impl TorDmTransport {
    /// A transport that starts Tor the first time something needs it.
    /// Debug test runs may ask for the loopback stand-in instead.
    pub fn new(dirs: TorDirs) -> Arc<Self> {
        #[cfg(debug_assertions)]
        if let Some(launch) = loopback::requested() {
            return Self::with_launch(dirs, launch);
        }
        Self::with_launch(dirs, Arc::new(service::start))
    }

    fn with_launch(dirs: TorDirs, launch: engine::Launch) -> Arc<Self> {
        Arc::new(Self {
            dirs,
            shared: Arc::new(Shared::new()),
            engine: Arc::new(engine::Engine::new(launch)),
            onion: OnceLock::new(),
        })
    }

    pub fn status(&self) -> TorStatus {
        self.shared.status()
    }

    /// Whether the app may run Tor now. A phone allows it only while Mosh
    /// is on screen or handles a push; a desktop always does.
    pub fn set_allowed(&self, allowed: bool) {
        self.engine.allow(allowed, &self.shared, &self.dirs);
    }

    /// Whether Android waits in the background with a room only Tor
    /// reaches: Tor then runs without [`Self::set_allowed`] too.
    pub fn set_waiting(&self, waiting: bool) {
        self.engine.wait(waiting, &self.shared, &self.dirs);
    }

    /// A loopback port that carries one connection through Tor to
    /// `host:port`, whatever the client asks for (`tunnel`). Tor comes up
    /// for it and is waited for if nothing else needs it, and may stop
    /// again once the connection ends. A Tor something else demanded is not
    /// waited for: its callers retry, and each wait would hold a bridge
    /// worker. An error means Tor may not run now, or is not running yet.
    pub fn tunnel(&self, host: String, port: u16) -> Result<u16, String> {
        let hold = self.engine.hold(&self.shared, &self.dirs);
        let wait = if self.engine.demanded() {
            std::time::Duration::ZERO
        } else {
            tunnel::START_WAIT
        };
        self.shared.status.running_within(wait)?;
        let runtime = self.engine.handle().ok_or("tor is not running")?;
        tunnel::open(&runtime, Arc::downgrade(&self.shared), (host, port), hold)
    }

    fn spawn<F>(&self, task: impl FnOnce(std::sync::Weak<Shared>) -> F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        if let Some(runtime) = self.engine.handle() {
            runtime.spawn(task(Arc::downgrade(&self.shared)));
        }
    }
}

const NO_ROOMS: &str = "tor carries frames to one peer, not to rooms";

impl DmTransport for TorDmTransport {
    fn open_room(
        &self,
        _room: &str,
        _channels: &[String],
        _listen_port: u16,
        _static_peer: Option<String>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn close_room(&self, _room: &str, _channels: &[String], _label: &str) {}

    fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> Result<(), PublishError> {
        if !self.shared.routes.holds(room) {
            return Err(PublishError::NoPeers(NO_ROOMS.to_string()));
        }
        if self.shared.routes.publish(room, channel, payload) {
            Ok(())
        } else {
            Err(PublishError::NoPeers(
                "no tor stream on the contact route".to_string(),
            ))
        }
    }

    /// Asks for a stream to `peer`. Opened at once while Tor runs, and by
    /// the next start otherwise; asking never starts Tor by itself.
    fn connect_peer(&self, peer: &AccountId) -> Result<(), String> {
        if self.shared.links.begin_dial(peer)? {
            self.spawn(|shared| links::dial(shared, peer.clone()));
        }
        Ok(())
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport {
        if self.shared.links.is_live(peer) {
            PeerTransport::Tor
        } else {
            PeerTransport::None
        }
    }

    fn peer_heard(&self, peer: &AccountId) {
        self.shared.links.hurry(peer);
    }

    fn reach_in(&self, peer: &AccountId, _info: &MeshInfo) -> PeerTransport {
        self.reach(peer)
    }

    fn note_counterpart(&self, _room: &str, counterpart: &Counterpart) {
        if let (Some(account), Some(onion)) = (counterpart.accounts.first(), counterpart.onion) {
            self.shared.links.set_onion(account, onion);
        }
    }

    fn demand(&self) {
        self.engine.demand(&self.shared, &self.dirs);
    }

    /// Read from the keystore, so it is known before Tor ever starts.
    fn local_onion(&self) -> Option<OnionAddress> {
        if let Some(onion) = self.onion.get() {
            return Some(*onion);
        }
        let onion = keys::Keys::open(&self.dirs)
            .and_then(|keys| keys.dm_onion())
            .ok()?;
        Some(*self.onion.get_or_init(|| onion))
    }

    fn contact_routes(&self) -> Option<&dyn ContactRoutes> {
        Some(self)
    }

    fn local_account(&self) -> Option<AccountId> {
        None
    }

    fn mesh_info(&self) -> Option<MeshInfo> {
        None
    }

    fn send_to_peer_stream(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        self.shared.links.send(peer, payload)
    }

    fn drain(&self) -> Vec<MossReceivedMessage> {
        let mut frames = std::mem::take(&mut *lock(&self.shared.inbox));
        frames.extend(self.shared.routes.drain());
        frames
    }
}

fn route_error(error: String) -> ContactAddressError {
    ContactAddressError::Failed(error)
}

impl ContactRoutes for TorDmTransport {
    /// Puts the route's key in the keystore and starts its onion service.
    fn host(
        &self,
        room: &str,
        seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        keys::Keys::open(&self.dirs)
            .and_then(|keys| keys.install(&keys::nickname(room)?, seed))
            .map_err(route_error)?;
        self.shared.routes.host(room, channels);
        self.demand();
        let room = room.to_string();
        self.spawn(move |shared| async move {
            if let Some(shared) = shared.upgrade() {
                routes::launch_host(&shared, &room);
            }
        });
        Ok(())
    }

    fn join(
        &self,
        room: &str,
        hosts: &[[u8; 32]],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        if hosts.is_empty() {
            return Err(route_error("a contact link names no host".into()));
        }
        let onions: Vec<OnionAddress> = hosts
            .iter()
            .copied()
            .map(OnionAddress::from_bytes)
            .collect();
        self.shared.routes.join(room, &onions, channels);
        self.demand();
        if let Some(runtime) = self.engine.handle() {
            routes::keep_dialing(&self.shared, &runtime, room);
        }
        Ok(())
    }

    /// A host that leaves a route retires its address generation: the
    /// service stops and its keys are deleted, so the old .onion is gone.
    fn leave(&self, room: &str, _channels: &[String]) {
        if !self.shared.routes.leave(room) {
            return;
        }
        let removed =
            keys::Keys::open(&self.dirs).and_then(|keys| keys.remove(&keys::nickname(room)?));
        if let Err(error) = removed {
            crate::diagnostics_log::write(
                crate::diagnostics_log::LogLevel::Warn,
                crate::diagnostics_log::kinds::ROOM,
                "contact address",
                &format!("could not delete the old onion keys: {error}"),
            );
        }
    }
}

#[cfg(test)]
mod redial_tests;
#[cfg(test)]
mod route_tests;
#[cfg(test)]
mod tests;
