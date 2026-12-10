//! Safe Moss adapter with feature-local ABI, callbacks, configuration, and node operations.
use crate::moss_runtime::{MossDynamicRuntime, MossRuntimeError};
use libloading::{Library, Symbol};
use std::{
    ffi::{c_void, CStr, CString},
    mem::ManuallyDrop,
    os::raw::c_char,
    sync::{Arc, LazyLock, Mutex, RwLock},
    time::Duration,
};

mod activity;
mod announcer;
mod callbacks;
mod config;
mod discovery;
mod identity;
mod info;
mod node;
mod onion;
mod onion_fast;
pub(crate) use onion::ends_share_subnet;
pub use onion::OnionRelayInfo;
pub(crate) use onion_fast::{unspent_tokens, UnspentTokens};
#[cfg(test)]
mod onion_script;
mod packets;
mod runtime;
mod streams;
mod symbols;
#[cfg(test)]
mod test_faults;
#[cfg(debug_assertions)]
mod test_network;
#[cfg(test)]
mod tests;
mod transport_owner;

pub use crate::stream_transport::STREAM_INBOX_CHANNEL_PREFIX;
pub(crate) use activity::{ActivityMode, ActivitySnapshot};
pub use announcer::announce_while_alive;
pub(crate) use callbacks::connected_peer_revision;
pub use callbacks::{
    clear_event_log, drain_received_messages, push_app_event, snapshot_event_log, wait_for_payload,
};
use callbacks::{on_moss_event, on_moss_message, on_stream_payload};
pub use config::{
    current_bind_interface, dual_protocol_port, node_config_json, pin_fast_relay_authority,
    set_bind_interface,
};
pub use info::library_version_once;
#[cfg(test)]
pub use onion_script::{onion_asked, OnionScript};
pub use packets::PACKET_INBOX_CHANNEL_PREFIX;
use symbols::*;
#[cfg(test)]
pub use test_faults::*;
#[cfg(test)]
pub static MOSS_TEST_LOCK: Mutex<()> = Mutex::new(());

const MOSS_OK: i32 = 0;
/// `Moss_Stop` on a node that was never started, as one built suspended.
const MOSS_ERR_NOT_STARTED: i32 = -3;
/// A message too large to send (moss errors.go), as one past the ABI's
/// `i32` length is.
const MOSS_ERR_MESSAGE_TOO_LARGE: i32 = -5;
const MOSS_ERR_NO_PEERS: i32 = -6;
/// `Moss_Start` could not bind its listen port (moss errors.go).
const MOSS_ERR_LISTEN_FAILED: i32 = -13;
const DEFAULT_WAIT_MS: u64 = 3000;
const POLL_MS: u64 = 50;
// Ed25519 public keys are fixed at 32 bytes in the Moss ABI.
const MOSS_PUBKEY_LEN: usize = 32;

pub type MossHandle = i64;

#[derive(Clone, Debug)]
pub struct MossEvent {
    pub event_type: i32,
    pub detail_json: String,
    pub epoch_millis: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MossReceivedMessage {
    pub channel: String,
    pub payload: Vec<u8>,
}

#[derive(Debug)]
pub enum MossFfiError {
    Runtime(MossRuntimeError),
    Symbol(String),
    InvalidCString(String),
    Operation { name: &'static str, code: i32 },
    DeliveryTimeout,
    IdentityUnavailable,
    InjectedPublishFailure(String),
    NoPeers,
    TransportOffline,
}

impl MossFfiError {
    /// True for the soft refusal a caller may want to swallow or retry, as
    /// opposed to a real transport or symbol failure.
    pub fn is_no_peers(&self) -> bool {
        matches!(self, Self::NoPeers)
    }

    /// True when `Moss_Start` could not bind its listen port.
    pub fn is_listen_failed(&self) -> bool {
        matches!(self, Self::Operation { code, .. } if *code == MOSS_ERR_LISTEN_FAILED)
    }
}

impl std::fmt::Display for MossFfiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runtime(error) => write!(formatter, "{error}"),
            Self::Symbol(symbol) => write!(formatter, "Moss symbol unavailable: {symbol}"),
            Self::InvalidCString(value) => write!(formatter, "Moss string contains NUL: {value}"),
            Self::Operation { name, code } => write!(formatter, "Moss {name} failed: {code}"),
            Self::DeliveryTimeout => write!(formatter, "Moss delivery timed out"),
            Self::IdentityUnavailable => {
                write!(formatter, "the node has no network id or no account key")
            }
            Self::InjectedPublishFailure(message) => write!(formatter, "{message}"),
            Self::NoPeers => write!(formatter, "no peers yet, so the message did not go out"),
            Self::TransportOffline => write!(formatter, "Mosh transport is offline"),
        }
    }
}

impl std::error::Error for MossFfiError {}

impl From<MossRuntimeError> for MossFfiError {
    fn from(error: MossRuntimeError) -> Self {
        Self::Runtime(error)
    }
}

pub struct MossFfiRuntime {
    _library: ManuallyDrop<Library>,
    init: MossInit,
    start: MossStart,
    stop: MossStop,
    subscribe: MossSubscribe,
    unsubscribe: MossSubscribe,
    join_room: MossJoinRoom,
    leave_room: MossSubscribe,
    subscribe_room: MossRoomChannel,
    unsubscribe_room: MossRoomChannel,
    publish_room: MossPublishRoom,
    set_room_peer_discovery: Option<MossRoomPeerDiscovery>,
    connect: MossConnect,
    connect_to_peer: MossConnect,
    publish: MossPublish,
    set_callback: MossSetCallback,
    set_event_callback: MossSetEventCallback,
    get_mesh_info: MossGetMeshInfo,
    get_nat_type: MossGetNatType,
    get_public_key: MossGetPublicKey,
    free: MossFree,
    set_key_store: MossSetKeyStore,
    version: Option<MossVersionFn>,
    last_error: Option<MossLastErrorFn>,
    peer_rtt: Option<MossPeerRttFn>,
    open_stream: Option<MossOpenStreamFn>,
    send_stream: Option<MossSendStreamFn>,
    on_stream: Option<MossOnStreamFn>,
    send_to_peer: Option<MossSendToPeerFn>,
    set_packet_callback: Option<MossSetPacketCallbackFn>,
    set_activity_mode: Option<MossSetActivityModeFn>,
    set_onion_relay: Option<MossSetOnionRelayFn>,
    onion_calls: Option<OnionCallSymbols>,
    #[cfg(target_os = "android")]
    notify_network_changed: Option<MossNotifyNetworkChangedFn>,
}

pub struct MossNode {
    runtime: Arc<MossFfiRuntime>,
    native: RwLock<transport_owner::NativeNode>,
    mesh_id: String,
    config_json: String,
    account_signer: ed25519_dalek::SigningKey,
}

#[derive(Debug, Clone, Default)]
pub struct MossNodeConfig {
    pub listen_port: u16,
    pub static_peer: Option<String>,
    pub bind_interface: Option<String>,
    pub onion_relay: crate::onion_relay::OnionRelay,
}
