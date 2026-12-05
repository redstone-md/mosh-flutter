mod admission_authentication;
mod background;
mod background_calls;
mod compact_invite;
mod contact;
pub(crate) mod contracts;
mod devices;
mod invitation_admission;
mod invitations;
mod invite;
pub(crate) mod invite_ownership;
mod native_media;
mod outbox;
pub(crate) mod transport;
mod wire;

use std::{collections::HashMap, sync::Arc};

use crate::account_id::AccountId;
pub use crate::attachment_runtime::VoiceMeta;
use crate::attachment_runtime::{OutgoingAttachment, StreamRange};
use crate::attachment_store::AttachmentStore;
use crate::conversation::dedup::SeenFrames;
use crate::conversation::history::Restore;
use crate::conversation::message_log::MessageLog;
use crate::conversation::outbound::{OnSent, Outbox};
use crate::conversation::previews::{AttachmentInput, AttachmentOffer};
use crate::conversation::runtime::{ConversationRuntime, ConversationSession};
use crate::conversation::transfer::Transfer;
use crate::conversation::{decode, encode, now_ms};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::mls_crypto::MlsSessionCrypto;
use crate::onion_address::OnionAddress;
use crate::outbound_delivery::OutboundAttemptRecord;
use crate::persistence::{Persistence, DM_HISTORY};
use crate::read_receipts::ReadReceiptsSetting;
pub(crate) use calls::state::{CallDirection, CallPhase, CallState};
pub use contracts::{
    AcceptInviteRequest, ActiveCall, AttachmentDescriptor, AttachmentSendResult, AttachmentState,
    AttachmentView, CallEvent, CallStarted, ChatMessage, CloseSessionResult, ConnectOutcome,
    DmOffer, DmSessionState, InviteCreated, MeshInfo, MessageDeliveryStatus, OutgoingCall,
    PeerDetail, PendingCall, PrivateDmRuntimeError, ReadReceiptBody, SendMessageResult,
    SessionListSnapshot, SessionSnapshot, SnapshotEvent, StartSessionRequest, TypingBody,
};
use invite::{build_invite_uri, listen_address, ParsedInvite};
pub use transport::PublishError;
pub use transport::{
    AnonymitySettings, Counterpart, DmTransport, MossDmTransport, PeerTransport, RoomMember,
    RoomMembers, RoutedDmTransport, TorDirs, TorDmTransport, TorPhase, TorStatus,
};
use wire::{
    blob_channel, channel_session_id, control_channel, data_channel, decode_json, BlobEnvelope,
    ChannelKind, ControlEnvelope, DataEnvelope,
};

/// What a DM calls itself in a log line about its room.
const KIND: &str = "dm";

// Retry cached handshake frames until the counterpart joins.
const HANDSHAKE_RESEND_MS: u64 = 2_000;
// Saved offline conversations retain probes without continuously re-encrypting.
const IDLE_HELLO_MAX_MS: u64 = 30_000;
// Repair pre-peer-id records after restart.
const PEER_ANNOUNCE_RESEND_MS: u64 = 5_000;
// Two missed keepalives establish loss; any authenticated frame resets both.
const LOST_WINDOW_MS: u64 = 25_000;
const KEEPALIVE_MS: u64 = 10_000;
const STREAM_BACKOFF_MS: u64 = 10_000;
// Message-id dedup permits bounded automatic retransmission until DeliveryAck.
const AUTO_RESEND_MS: u64 = 15_000;
const AUTO_RESEND_MAX: u32 = 10;
// Re-offers recover lost accepts until the ring budget is spent.
const CALL_RESEND_MS: u64 = 2_000;

use crate::conversation::read_events::push_read_event;
use crate::conversation::typing::{self as typing_shared, TypingGate};
use contracts::{prune_read_ids, READ_HISTORY_KEEP};

/// What moved a session's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionEvent {
    /// The counterpart's KeyPackage or Welcome arrived.
    HandshakeFrame,
    /// A frame that MLS-decrypted, so only the counterpart can have sent it.
    AuthenticatedFrame,
    /// The counterpart stayed out of the transport's reachable set for the
    /// whole lost window.
    CounterpartLost,
}

/// The session state machine. `Connected` is only ever reached on evidence
/// from the other side, and only ever left when that side goes away.
fn next_state(current: DmSessionState, event: SessionEvent) -> DmSessionState {
    match (current, event) {
        (DmSessionState::Pending, SessionEvent::HandshakeFrame) => DmSessionState::Handshaking,
        (_, SessionEvent::AuthenticatedFrame) => DmSessionState::Connected,
        (DmSessionState::Connected, SessionEvent::CounterpartLost) => DmSessionState::Handshaking,
        (other, _) => other,
    }
}

/// The queued messages of one session in the order they were written. The
/// stamp is the order the user typed in; the id breaks a same-millisecond tie
/// the same way on every run.
fn queued_in_order(attempts: &HashMap<String, OutboundAttemptRecord>) -> Vec<String> {
    let mut queued: Vec<(u64, &String)> = attempts
        .iter()
        .filter(|(_, attempt)| attempt.delivery_status == MessageDeliveryStatus::Queued)
        .map(|(id, attempt)| (attempt.sent_at_ms, id))
        .collect();
    queued.sort();
    queued.into_iter().map(|(_, id)| id.clone()).collect()
}

use crate::moss_ffi::{MossFfiRuntime, MossReceivedMessage};
use crate::shared_node::SharedMossNode;

pub struct PrivateDmRuntime {
    sessions: ConversationRuntime<PrivateDmSession>,
    /// The one door every DM frame goes through, in and out.
    transport: Arc<dyn DmTransport>,
    /// The native call engine's hub, created with the first call that
    /// prepares media.
    native_media: Option<Arc<crate::native_call::Hub>>,
    lost_window_ms: u64,
    device_link: Option<devices::DeviceDmLink>,
    background_calls: Option<Vec<crate::persistence::background_calls::BackgroundCallState>>,
    wake: crate::conversation::wake::WakeSetup,
    contact: contact::ContactDesk,
}

struct PrivateDmSession {
    plus_schedule: crate::plus::PlusSchedule,
    wake: wake::WakeBook,
    invitation: Option<invitations::InviteLifecycle>,
    deletions: crate::message_deletion::DeletionBook,
    history_last_rx_ms: u64,
    recovery_boot_ms: u64,
    /// When the last immediate recovery pull went out; the pump waits a
    /// retry interval before repeating it.
    recovery_pull_ms: u64,
    membership: Option<devices::DeviceMembership>,
    device_signer: Option<ed25519_dalek::SigningKey>,
    store: Option<Arc<Persistence>>,
    device_connect_requested: std::collections::HashSet<AccountId>,
    room_discovery_peers: Option<Vec<AccountId>>,
    // The last identity claim sent; it holds back an unchanged one, never
    // stands for trust.
    last_identity_advertisement: Option<devices::Advertisement>,
    local_claim_signer: devices::LocalClaimSigner,
    role: SessionRole,
    state: DmSessionState,
    // When the last authenticated frame from the counterpart was drained, on
    // the tick's clock. The lost window and the keepalive count from here.
    last_authenticated_rx_ms: u64,
    // An authenticated frame arrived since the last tick; the tick stamps it.
    authenticated_since_tick: bool,
    // The counterpart's Hello is waiting for our answer.
    hello_answer_due: bool,
    // Until when served chunks skip the moss stream after it refused one.
    stream_backoff_until_ms: u64,
    device_id: String,
    participant_id: String,
    session_id: String,
    mesh_id: String,
    fingerprint: String,
    // Persisted: nothing relearns this after the handshake completes
    // (pump_handshake only resends while !peer_joined), and losing it makes the
    // session unable to tell whether the counterpart is reachable at all.
    peer_account: Option<AccountId>,
    // How the counterpart may be reached: its onion and whether it is
    // trusted with the direct path. Persisted with the record.
    route: route::ContactRoute,
    // The node this session last told a trusted counterpart.
    address: node_address::AddressAdvertisement,
    // Set when a persisted field changed after the record was last written, so
    // persist_session_tail rewrites a record it already finalized. peer_account
    // is the only such field: it can arrive, or change on a peer re-handshake,
    // long after the MLS group exists.
    record_dirty: bool,
    last_peer_announce_ms: u64,
    last_hello_send_ms: u64,
    // None preserves initial negotiation; Some backs off recovery after loss.
    recovery_hello_delay_ms: Option<u64>,
    // The peer id last handed to the transport as an explicit connect target.
    // moss retries a registered target on its own, so each id value needs
    // exactly one call; a re-handshake under a fresh id re-registers.
    connect_requested_for: Option<AccountId>,
    // What the last connect request answered, for the diagnostics card.
    last_connect_outcome: Option<ConnectOutcome>,
    // The path to the counterpart in the last mesh report. The field log
    // reports its changes; the outbox waits while it is None.
    logged_reach: PeerTransport,
    // The outbox's run of failed sends, while it lasts.
    queue_failure: Option<outbox::QueueFailure>,
    invite_uri: Option<String>,
    // Transport coordinates kept so the persisted session record can be
    // rebuilt verbatim (notably to refresh the joiner's group_id after join).
    listen_port: u16,
    static_peer: Option<String>,
    // The remote peer's display name, learned from the first inbound frame.
    peer_display_name: Option<String>,
    // Our side of the MLS handshake is done: Alice added Bob, or Bob joined.
    peer_joined: bool,
    transport: Arc<dyn DmTransport>,
    crypto: MlsSessionCrypto,
    messages: MessageLog<ChatMessage>,
    seen: SeenFrames,
    // Call controls this device published. Their envelope names no sender,
    // so Moss's echo of one is known by its bytes before MLS refuses it.
    published: SeenFrames,
    control_channel: String,
    data_channel: String,
    blob_channel: String,
    transfer: Transfer,
    outbound_attempts: HashMap<String, OutboundAttemptRecord>,
    call: Option<CallState>,
    call_occupancy: calls::CallOccupancy,
    call_ends: calls::CallEndRetries,
    call_controls: calls::CallProtocolBook,
    call_admission_blocked: bool,
    // MLS handshake retransmit state. Bob keeps his published KeyPackage here
    // and re-sends it (throttled by HANDSHAKE_RESEND_MS) until he joins; Alice
    // caches the Welcome she produced so she can re-answer a repeat KeyPackage
    // without re-running add_members (which would advance the group epoch).
    pending_key_package: Option<Vec<u8>>,
    pending_welcome: Option<Vec<u8>>,
    last_handshake_send_ms: u64,
    // Message ids whose delivery state changed from an INBOUND frame (peer's
    // DeliveryAck); the runtime drains this to persist those rows, since the
    // session itself cannot reach persistence.
    dirty_outbound: Vec<String>,
    // Received texts whose receipt waits for the runtime to save their rows.
    acks_due: Vec<String>,
    // Wall-clock deadline of the peer's typing hint, if one stands. The peer
    // refreshes it inside the window while it keeps typing; silence lets it
    // lapse and its own message clears it at once.
    peer_typing_until_ms: Option<u64>,
    // The send-cadence gate for our own TypingIndicator publishes.
    typing_gate: TypingGate,
    // Message ids of OUR OWN messages the counterpart has authenticated a
    // read of (survives a restart via the session record), plus the ids of
    // the counterpart's messages we have already receipted, so
    // `mark_viewed` sends nothing twice.
    peer_read_ids: Vec<String>,
    sent_read_ids: Vec<String>,
}

#[derive(Clone, Copy)]
enum SessionRole {
    Alice,
    Bob,
}

impl PrivateDmRuntime {
    pub fn from_shared(
        moss: Arc<MossFfiRuntime>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        Self::from_shared_node(SharedMossNode::new(moss), attachment_store, persistence)
    }

    /// The constructor a real client uses: every runtime in the process is
    /// handed the SAME holder, so DMs, channels, groups and orgs all end up on
    /// one node. `from_shared` mints a private holder instead, which is what
    /// tests running two peers over real moss in one process need.
    pub fn from_shared_node(
        shared_node: Arc<SharedMossNode>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        let transport = MossDmTransport::new(shared_node.clone());
        Self::on_node(shared_node, transport, attachment_store, persistence)
    }

    pub(super) fn on_node(
        shared_node: Arc<SharedMossNode>,
        transport: Arc<dyn DmTransport>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        match persistence {
            Some(store) => Self::with_device_node(
                transport,
                attachment_store,
                store,
                devices::MossDeviceNode::new(shared_node),
            ),
            None => Self::with_transport(transport, attachment_store, None),
        }
    }

    /// A runtime on any transport. Production passes the moss transport; a
    /// test passes an in-memory one and decides what gets through.
    pub fn with_transport(
        transport: Arc<dyn DmTransport>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        Self {
            sessions: ConversationRuntime::new(attachment_store, persistence, DM_HISTORY),
            native_media: None,
            transport,
            lost_window_ms: LOST_WINDOW_MS,
            device_link: None,
            background_calls: None,
            wake: Default::default(),
            contact: Default::default(),
        }
    }

    /// Put this session's room on the transport, subscribing its three
    /// channels.
    fn open_dm_room(
        &mut self,
        mesh_id: &str,
        session_id: &str,
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<(), PrivateDmRuntimeError> {
        self.transport
            .open_room(
                mesh_id,
                &session_channels(session_id),
                listen_port,
                static_peer,
            )
            .map_err(PrivateDmRuntimeError::Moss)
    }

    fn session_mut(
        &mut self,
        session_id: &str,
    ) -> Result<&mut PrivateDmSession, PrivateDmRuntimeError> {
        self.sessions
            .get_mut(session_id)
            .ok_or(PrivateDmRuntimeError::MissingSession)
    }

    fn session_ref(&self, session_id: &str) -> Result<&PrivateDmSession, PrivateDmRuntimeError> {
        self.sessions
            .get(session_id)
            .ok_or(PrivateDmRuntimeError::MissingSession)
    }
}

// The session's own machinery, split by channel and concern. Every piece
// below is `impl PrivateDmSession` on the same struct; the split is for
// reading, not for privacy.
mod blob;
mod calls;
mod control;
mod data;
mod deletion;
mod liveness;
mod plus;
mod session;
mod snapshot;
mod typing;
pub(crate) mod wake;
pub(crate) mod wake_preview;

#[cfg(test)]
#[path = "private_dm_runtime/write_coherence_tests.rs"]
mod write_coherence_tests;

impl SessionRole {
    fn as_str(self) -> &'static str {
        match self {
            SessionRole::Alice => "alice",
            SessionRole::Bob => "bob",
        }
    }
}

/// The three channels one DM subscribes to inside its room.
fn session_channels(session_id: &str) -> [String; 3] {
    [
        control_channel(session_id),
        data_channel(session_id),
        blob_channel(session_id),
    ]
}

#[cfg(test)]
#[path = "private_dm_runtime/state_tests.rs"]
mod state_tests;

#[cfg(test)]
#[path = "private_dm_runtime/outbox_tests.rs"]
mod outbox_tests;

#[cfg(test)]
mod durability_tests;

#[cfg(test)]
#[path = "private_dm_runtime/blob_route_tests.rs"]
mod blob_route_tests;

#[cfg(test)]
#[path = "private_dm_runtime/anonymity_tests.rs"]
mod anonymity_tests;
#[cfg(test)]
#[path = "private_dm_runtime/node_address_tests.rs"]
mod node_address_tests;

#[cfg(test)]
#[path = "private_dm_runtime/field_log_tests.rs"]
mod field_log_tests;
#[cfg(test)]
#[path = "private_dm_runtime/outbox_waiting_tests.rs"]
mod outbox_waiting_tests;
#[cfg(test)]
#[path = "private_dm_runtime/reachability_tests.rs"]
mod reachability_tests;
#[cfg(test)]
#[path = "private_dm_runtime/runtime_tests.rs"]
mod tests;

mod actions;
mod lifecycle;
mod node_address;
mod pending_join;
mod resend;
mod room_offer;
mod route;
mod service;
mod session_transport;
mod storage;
