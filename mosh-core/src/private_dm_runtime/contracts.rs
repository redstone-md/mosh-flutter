use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;

use crate::conversation::message_log::{ConversationMessage, LogError};
use crate::mls_crypto::MlsCryptoError;
use crate::outbound_delivery::MessageDeliveryMeta;
pub use crate::outbound_delivery::MessageDeliveryStatus;
use flutter_rust_bridge::frb;

// Shapes a DM shares with the other kinds. They live beside the shared code
// that builds them; a DM only re-exports them so `private_dm_runtime::X` keeps
// naming the same type it always did.
pub use super::transport::PeerTransport;
pub use crate::conversation::attachments::{
    AttachmentDescriptor, AttachmentSendResult, AttachmentState, AttachmentView,
};
pub use crate::conversation::dm_offers::DmOffer;
pub use crate::conversation::mesh::{MeshInfo, PeerDetail, SnapshotEvent};

/// Where a DM stands, as proven by the other side. `Connected` is only
/// reached on an MLS-authenticated frame from the counterpart and only left
/// when the counterpart drops out of reach.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmSessionState {
    /// Invite created or accepted; nothing from the counterpart yet.
    Pending,
    /// The counterpart's handshake frame arrived, or it was connected and is
    /// out of reach now. Nothing authenticated has come back since.
    Handshaking,
    /// The counterpart answered with an authenticated frame.
    Connected,
}

/// Initial text history import on a linked installation. Completion is durable.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmHistorySyncState {
    WaitingForSource,
    Importing,
    Complete,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmDeviceRevocationState {
    Pending,
    Applied,
    Revoked,
}

/// What the last request to reach the counterpart answered, for the
/// diagnostics card. moss keeps retrying a requested target on its own, so
/// "requested" is the good outcome; a failure means moss would not take the
/// request at all, and the runtime asks again on its next tick. The error
/// text goes to the log, where it can be read in full.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectOutcome {
    Requested,
    Failed,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartSessionRequest {
    pub display_name: String,
    pub listen_port: u16,
    pub static_peer: Option<String>,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct InviteCreated {
    pub invite_uri: String,
    pub session_id: String,
    pub mesh_id: String,
    pub fingerprint: String,
    pub listen_address: String,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptInviteRequest {
    pub invite_uri: String,
    pub display_name: String,
    pub listen_port: u16,
    pub static_peer: Option<String>,
    /// The link was read from a QR on the other person's screen, in person.
    /// Only such a contact starts trusted with the direct path (MOSH-175).
    #[serde(default)]
    #[frb(default = false)]
    pub in_person: bool,
}

/// The MLS-encrypted body of a `TypingIndicator` (DM and group share it).
/// The device name lets the receiver label the hint with an authenticated
/// name; `until_ms` is the sender's own claim and stays advisory — the
/// receiver stamps the hint with its own clock so a skewed sender cannot
/// stretch it.
#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypingBody {
    pub device: String,
    pub until_ms: u64,
}

/// The MLS-encrypted body of a `ReadReceipt`: the id of ONE message the
/// sender has seen. One id per frame (the ack shape) keeps a lost receipt
/// re-sendable as the same single-frame problem a lost ack already is — a
/// batch would lose or re-deliver every id together. Anything else in the
/// frame is the transport's business; the receipt is only this id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadReceiptBody {
    pub message_id: String,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct SessionSnapshot {
    /// Account-wide admission, including leases held by linked installations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_availability: Option<CallAvailability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletion_summary: Option<crate::message_deletion::types::DeletionSummary>,
    /// What arrived since the user last viewed this conversation. The poll
    /// and the list fill it in; other answers leave it absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<crate::conversation::read_marks::UnreadState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_revocation: Option<DmDeviceRevocationState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_sync: Option<DmHistorySyncState>,
    pub session_id: String,
    pub mesh_id: String,
    pub role: String,
    /// The local device's own display name.
    pub display_name: String,
    /// The remote peer's display name, learned from inbound messages/control.
    /// Empty until the first inbound frame from the peer is seen.
    pub peer_display_name: String,
    pub state: DmSessionState,
    /// How the counterpart is reachable through moss right now.
    pub transport: PeerTransport,
    /// The counterpart's account id, once a handshake frame carried it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_account_id: Option<String>,
    /// The user trusts this contact with the direct path. When false every
    /// frame goes through Tor or waits.
    #[frb(default = false)]
    pub trusted: bool,
    /// The route policy sends this chat through Tor only, so the contact
    /// never sees this device's IP. What the header shows.
    #[frb(default = false)]
    pub anonymous: bool,
    /// What the last request to reach the counterpart answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_connect_outcome: Option<ConnectOutcome>,
    pub invite_uri: Option<String>,
    /// Durable first admission controls creator invitation actions. Offline
    /// status never makes a consumed invitation available again.
    pub invite_available: bool,
    pub fingerprint: String,
    pub messages: Vec<ChatMessage>,
    pub attachments: Vec<AttachmentView>,
    pub mesh: Option<MeshInfo>,
    pub events: Vec<SnapshotEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_call: Option<PendingCall>,
    /// Wall-clock deadline of the peer's typing hint, if one stands. Absent
    /// when the peer is not typing; a poll past the deadline simply stops
    /// carrying the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_typing_until_ms: Option<u64>,
    /// Present while the local user is placing a call and waiting for the peer
    /// to answer (caller-side "ringing" state).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outgoing_call: Option<OutgoingCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_call: Option<ActiveCall>,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CallAvailability {
    Busy,
    Conflict,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct SessionListSnapshot {
    pub sessions: Vec<SessionSnapshot>,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct CloseSessionResult {
    pub session_id: String,
    pub closed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<crate::message_deletion::MessageMetadata>,
    pub from_device: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<AttachmentDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_event: Option<CallEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_status: Option<MessageDeliveryStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_count: Option<u32>,
    /// The [[Read receipt]] on the user's OWN message: `Some(true)` once the
    /// counterpart's authenticated receipt landed, absent until then (and
    /// always absent for the counterpart's messages — they have nothing to
    /// learn about their own reads). Additive and skip-when-none, so old
    /// snapshots and old history rows stay valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<bool>,
}

impl ConversationMessage for ChatMessage {
    fn metadata(&self) -> Option<&crate::message_deletion::MessageMetadata> {
        self.metadata.as_ref()
    }
    fn metadata_mut(&mut self) -> &mut Option<crate::message_deletion::MessageMetadata> {
        &mut self.metadata
    }
    fn erase_content(&mut self) {
        self.body.clear();
        self.attachment = None;
        self.call_event = None;
        self.delivery_status = None;
        self.delivery_error = None;
        self.retryable = None;
        self.retry_count = None;
    }
    fn is_service(&self) -> bool {
        self.call_event.is_some()
    }
    fn call_id(&self) -> Option<&str> {
        self.call_event.as_ref().map(|c| c.call_id.as_str())
    }

    fn message_id(&self) -> Option<&str> {
        self.message_id.as_deref()
    }

    fn set_message_id(&mut self, message_id: String) {
        self.message_id = Some(message_id);
    }

    fn sent_at_ms(&self) -> Option<u64> {
        self.sent_at_ms
    }

    fn set_sent_at_ms(&mut self, sent_at_ms: u64) {
        self.sent_at_ms = Some(sent_at_ms);
    }

    fn body(&self) -> &str {
        &self.body
    }

    /// A DM has two participants and no fingerprint on the message, so the
    /// sender's device name is what tells the two apart.
    fn author(&self) -> &str {
        &self.from_device
    }

    fn attachment(&self) -> Option<&AttachmentDescriptor> {
        self.attachment.as_ref()
    }

    fn set_delivery(&mut self, delivery: MessageDeliveryMeta) {
        self.delivery_status = delivery.delivery_status;
        self.delivery_error = delivery.delivery_error;
        self.retryable = delivery.retryable;
        self.retry_count = delivery.retry_count;
    }

    fn delivery_status(&self) -> Option<MessageDeliveryStatus> {
        self.delivery_status
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingCall {
    pub call_id: String,
    pub superseded_call_id: Option<String>,
    pub from_device: String,
    /// Answer requested locally; media waits for the caller's selected device.
    pub answer_pending: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OutgoingCall {
    pub call_id: String,
    pub superseded_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveCall {
    pub call_id: String,
    pub superseded_call_id: Option<String>,
    /// "caller" or "callee".
    pub direction: String,
    /// Unix millis when the call became Active; the running timer
    /// renders from this anchor.
    pub started_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallEvent {
    /// "completed", "missed" or "update_required" (incompatible call engines).
    pub kind: String,
    pub duration_ms: u64,
    pub call_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CallStarted {
    pub session_id: String,
    pub call_id: String,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct SendMessageResult {
    pub session_id: String,
    pub state: DmSessionState,
    pub ciphertext_bytes: usize,
    pub message_id: String,
    pub sent_at_ms: u64,
    pub delivery_status: MessageDeliveryStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_error: Option<String>,
}

#[derive(Debug)]
pub enum PrivateDmRuntimeError {
    /// A text over [`crate::conversation::MAX_TEXT_CHARS`].
    BodyTooLarge,
    PayloadTooLarge,
    Deletion(crate::message_deletion::DeletionError),
    Revoked,
    Moss(String),
    OpenMls(String),
    Codec(String),
    InvalidInvite(String),
    NotReady,
    MissingSession,
    MissingMessage(String),
    DuplicateSession(String),
    Attachment(String),
    MissingAttachment(String),
    /// At-rest persistence layer failure (encrypted redb store or the OS
    /// keychain backing the DEK). Surfaced as a distinct variant -- not
    /// folded into `Moss` -- so the fail-closed path (DEK unavailable while a
    /// DB exists, corrupt DEK, etc.) is identifiable in diagnostics without
    /// parsing the message text. First wired consumer: `api::private_dm`
    /// `ensure_runtime` (ADR 0011 SecureSecretStore).
    Persistence(String),
}

#[path = "contracts/persistence.rs"]
mod persistence;
pub use persistence::{prune_read_ids, PersistedSession, READ_HISTORY_KEEP};

#[cfg(test)]
#[path = "contracts_tests.rs"]
mod tests;

#[path = "error.rs"]
mod error;
