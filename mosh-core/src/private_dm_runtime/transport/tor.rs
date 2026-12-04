//! The anonymous DM transport: arti embedded in the core (MOSH-175).
//!
//! The installation hosts one onion service and reaches a counterpart by its
//! onion address. Neither side ever learns the other's IP. Every frame goes
//! to one peer over a Tor stream as a length-prefixed directed frame (the
//! same framing the Moss stream carrier uses), so the runtime sees ordinary
//! DM channels. Rooms do not exist here: `publish` refuses, and the route
//! policy in front of this transport carries a room frame to its counterpart
//! instead.
//!
//! The trait is synchronous and runs under the runtime's lock, while a Tor
//! connect takes seconds. So nothing here blocks: `connect_peer` starts a
//! dialer that keeps one stream per peer open on the transport's own tokio
//! runtime, `reach` reports whether that stream is up right now, and a send
//! only queues the frame on it.

mod framing;
mod links;
mod service;
pub mod status;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::{Counterpart, DmTransport, PeerTransport, PublishError};
use crate::account_id::AccountId;
use crate::conversation::mesh::MeshInfo;
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
pub use status::{TorPhase, TorStatus};

/// Where arti keeps its state (guards, the onion service key) and its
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

/// State the transport shares with its tasks.
pub(super) struct Shared {
    status: Mutex<TorStatus>,
    client: OnceLock<Arc<service::Client>>,
    onion: OnceLock<OnionAddress>,
    inbox: Mutex<Vec<MossReceivedMessage>>,
    links: links::Links,
}

impl Shared {
    fn new() -> Self {
        Self {
            status: Mutex::new(TorStatus::of(TorPhase::Starting)),
            client: OnceLock::new(),
            onion: OnceLock::new(),
            inbox: Mutex::new(Vec::new()),
            links: links::Links::default(),
        }
    }

    pub(super) fn set_status(&self, status: TorStatus) {
        *lock(&self.status) = status;
    }

    pub(super) fn status(&self) -> TorStatus {
        lock(&self.status).clone()
    }

    /// Files one inbound frame. Only a DM session's own channels are taken:
    /// device and contact frames never arrive over Tor.
    pub(super) fn file(&self, frame: &[u8]) {
        let Some(message) = crate::stream_transport::directed_message(frame) else {
            return;
        };
        if super::super::wire::channel_session_id(&message.channel).is_none() {
            return;
        }
        let mut inbox = lock(&self.inbox);
        if inbox.len() < INBOX_CAP {
            inbox.push(message);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

pub struct TorDmTransport {
    /// Owned here, never by a task, so dropping the transport stops every
    /// task from outside the runtime.
    runtime: Option<tokio::runtime::Runtime>,
    shared: Arc<Shared>,
}

impl TorDmTransport {
    /// Starts Tor in the background: the onion address is known within
    /// moments, the network takes longer, and a start that never finishes
    /// shows up as [`TorPhase::Failed`].
    pub fn start(dirs: TorDirs) -> Arc<Self> {
        let shared = Arc::new(Shared::new());
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mosh-tor")
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                shared.set_status(TorStatus::failed(error.to_string()));
                return Arc::new(Self {
                    runtime: None,
                    shared,
                });
            }
        };
        runtime.spawn(service::run(
            Arc::clone(&shared),
            dirs,
            runtime.handle().clone(),
        ));
        Arc::new(Self {
            runtime: Some(runtime),
            shared,
        })
    }

    pub fn status(&self) -> TorStatus {
        self.shared.status()
    }
}

impl Drop for TorDmTransport {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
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

    fn publish(&self, _room: &str, _channel: &str, _payload: &[u8]) -> Result<(), PublishError> {
        Err(PublishError::NoPeers(NO_ROOMS.to_string()))
    }

    fn connect_peer(&self, peer: &AccountId) -> Result<(), String> {
        let Some(runtime) = &self.runtime else {
            return Err(self.status().to_string());
        };
        if self.shared.links.begin_dial(peer)? {
            runtime.spawn(links::dial(Arc::downgrade(&self.shared), peer.clone()));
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

    fn reach_in(&self, peer: &AccountId, _info: &MeshInfo) -> PeerTransport {
        self.reach(peer)
    }

    fn note_counterpart(&self, _room: &str, counterpart: &Counterpart) {
        if let (Some(account), Some(onion)) = (counterpart.accounts.first(), counterpart.onion) {
            self.shared.links.set_onion(account, onion);
        }
    }

    fn local_onion(&self) -> Option<OnionAddress> {
        self.shared.onion.get().copied()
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
        std::mem::take(&mut *lock(&self.shared.inbox))
    }
}

#[cfg(test)]
mod tests;
