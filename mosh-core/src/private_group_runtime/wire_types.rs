//! The group wire envelopes: control, data, blob.

use std::sync::Arc;

use super::GroupSession;

use serde::{Deserialize, Serialize};

use crate::attachment_runtime::{ChunkFrame, ChunkRequest};
use crate::conversation::runtime::ConversationRuntime;
use crate::private_dm_runtime::DmTransport;
use crate::shared_node::SharedMossNode;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(super) enum ControlEnvelope {
    History {
        group_id: String,
        frame: crate::conversation::recovery::wire::HistoryFrame,
    },
    PlusMetadata {
        group_id: String,
        frame: crate::plus::SealedPlusFrame,
    },
    MessageDeletion {
        group_id: String,
        frame: crate::message_deletion::protocol::DeletionFrame,
    },
    NameMetadata {
        group_id: String,
        operation: super::names::NameOperation,
        epoch: u64,
        ciphertext_b64: String,
    },
    KeyPackage {
        group_id: String,
        participant_id: String,
        from_device: String,
        from_fingerprint: String,
        key_package_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        joiner_binding: Option<crate::sender_auth::SenderProof>,
        /// The joiner's onion, for an admin who reaches it over Tor.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member_route: Option<crate::sender_auth::SenderProof>,
    },
    Welcome {
        group_id: String,
        for_participant_id: String,
        from_fingerprint: String,
        welcome_b64: String,
        commit_b64: String,
        tree_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        admission_binding: Option<crate::sender_auth::SenderProof>,
        /// Every member's onion, so the joiner knows the members at once.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        member_routes: Vec<crate::sender_auth::SenderProof>,
        /// The room secret, sealed for the epoch this Welcome starts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room: Option<String>,
    },
    Commit {
        group_id: String,
        from_fingerprint: String,
        commit_b64: String,
        /// Org groups: the author's verified roster version (ADR 0005). A
        /// commit from a not-yet-admin with a NEWER version is buffered
        /// until that roster arrives instead of being dropped.
        #[serde(default)]
        roster_version: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        admission_binding: Option<crate::sender_auth::SenderProof>,
    },
    AdminHandoff {
        group_id: String,
        from_fingerprint: String,
        next_admin_fingerprint: String,
    },
    SelfRemove {
        group_id: String,
        from_fingerprint: String,
        proposal_b64: String,
        /// The leaver's signed `LeaveStatement`, which outlives the epoch
        /// the proposal belongs to. Clients before it send none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leave_statement_b64: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name_state_proof_b64: Option<String>,
    },
    /// A member's answer to a leave whose leaf its tree no longer holds,
    /// named by signature key (hex). The leaver stops sending on it.
    Departed { group_id: String, signer: String },
    /// AttachmentManifest encrypted as an MLS application message, broadcast
    /// to every member so they can later request the chunks.
    AttachmentManifest {
        group_id: String,
        participant_id: String,
        from_device: String,
        from_fingerprint: String,
        manifest_ciphertext_b64: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent_at_ms: Option<u64>,
    },
    /// A private-DM invitation aimed at one group member.
    DmOffer {
        group_id: String,
        offer_ciphertext_b64: String,
    },
    /// A member stuck behind missing commits asks for a replay (spec §7).
    ResyncRequest {
        group_id: String,
        from_fingerprint: String,
        have_epoch: u64,
    },
    /// Admin-served replay of logged commits >= the requested epoch. An
    /// empty list tells the requester the gap is unbridgeable.
    ResyncResponse {
        group_id: String,
        for_fingerprint: String,
        commits: Vec<ResyncCommit>,
    },
    /// Liveness hint published while one member types. The body — a JSON
    /// object naming the device and the sender-claimed expiry — travels
    /// MLS-encrypted exactly like an AttachmentManifest, so only group
    /// members can mint one and a mesh bystander cannot forge it. The
    /// receiver owns the expiry; old clients fail to decode the unknown
    /// variant and drop the frame.
    TypingIndicator {
        group_id: String,
        from_device: String,
        from_fingerprint: String,
        typing_ciphertext_b64: String,
    },
    /// A member device's wake address and the group's preview key for it
    /// (conversation::wake), MLS-encrypted like a typing hint. Old clients
    /// fail to decode the unknown variant and drop the frame.
    WakeAddress {
        group_id: String,
        wake_ciphertext_b64: String,
    },
    /// Where members' onion services answer, each claim signed by its own
    /// member (`routes`). Old clients drop the unknown variant.
    MemberRoutes {
        group_id: String,
        routes: Vec<crate::sender_auth::SenderProof>,
        /// The room secret, sealed for the epoch the frame was sent in, from
        /// a member the group is on Moss for (ADR 0059).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room: Option<String>,
    },
}

impl ControlEnvelope {
    pub(super) fn is_application(&self) -> bool {
        matches!(
            self,
            Self::AttachmentManifest { .. }
                | Self::History { .. }
                | Self::PlusMetadata { .. }
                | Self::MessageDeletion { .. }
                | Self::DmOffer { .. }
                | Self::TypingIndicator { .. }
                | Self::NameMetadata { .. }
                | Self::WakeAddress { .. }
                | Self::Departed { .. }
        )
    }
    pub(super) fn group_id(&self) -> &str {
        match self {
            Self::History { group_id, .. } => group_id,
            Self::PlusMetadata { group_id, .. } => group_id,
            Self::MessageDeletion { group_id, .. } => group_id,
            Self::NameMetadata { group_id, .. } => group_id,
            Self::KeyPackage { group_id, .. }
            | Self::Welcome { group_id, .. }
            | Self::Commit { group_id, .. }
            | Self::AdminHandoff { group_id, .. }
            | Self::SelfRemove { group_id, .. }
            | Self::Departed { group_id, .. }
            | Self::AttachmentManifest { group_id, .. }
            | Self::DmOffer { group_id, .. }
            | Self::ResyncRequest { group_id, .. }
            | Self::ResyncResponse { group_id, .. }
            | Self::TypingIndicator { group_id, .. }
            | Self::WakeAddress { group_id, .. }
            | Self::MemberRoutes { group_id, .. } => group_id,
        }
    }
}

/// The MLS-encrypted body of a group `TypingIndicator` — the same shape the
/// DM hint carries, re-exported through the DM contracts.
pub(super) type GroupTypingBody = crate::private_dm_runtime::contracts::TypingBody;

/// One member currently typing, as the group snapshot names it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TypingMember {
    /// The member's device fingerprint — the same id the message log keys
    /// authors by, so the UI can match avatar/roster data.
    pub fingerprint: String,
    /// The typing member's display name, learned from the frame's
    /// `from_device` (and re-learned through message traffic).
    pub display_name: String,
    /// Wall-clock deadline of the hint; the receiver's clock, not the
    /// sender's claim.
    pub until_ms: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ResyncCommit {
    pub(super) epoch: u64,
    pub(super) commit_b64: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct DataEnvelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::message_deletion::MessageOrigin>,
    pub(super) group_id: String,
    pub(super) participant_id: String,
    pub(super) from_device: String,
    pub(super) from_fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sent_at_ms: Option<u64>,
    pub(super) ciphertext_b64: String,
}

/// Blob channel traffic. Chunk payloads are AES-GCM sealed by the
/// attachment runtime, so this envelope is plain routing metadata.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(super) enum BlobEnvelope {
    Request {
        participant_id: String,
        request: ChunkRequest,
    },
    Chunk {
        participant_id: String,
        frame: ChunkFrame,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct PersistedGroupSession {
    pub(super) group_id: String,
    pub(super) mesh_id: String,
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) names: super::names::GroupNames,
    pub(super) display_name: String,
    pub(super) participant_id: String,
    pub(super) device_fingerprint: String,
    pub(super) creator_fingerprint: String,
    pub(super) current_admin_fingerprint: String,
    pub(super) is_admin: bool,
    pub(super) invite_uri: Option<String>,
    pub(super) joined: bool,
    pub(super) signer_public: Vec<u8>,
    pub(super) mls_group_id: Vec<u8>,
    pub(super) listen_port: u16,
    pub(super) static_peer: Option<String>,
    #[serde(default)]
    pub(super) org_pubkey: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "super::wake::GroupWakeRecord::is_empty"
    )]
    pub(super) wake: super::wake::GroupWakeRecord,
    /// This branch lost an org fork (ADR 0005). Kept across restarts so a
    /// losing branch never acts as an admin again; a rejoin is a new record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) forked_off: bool,
    #[serde(default, skip_serializing_if = "super::routes::MemberRoutes::is_empty")]
    pub(super) routes: super::routes::MemberRoutes,
    /// What the group's room on Moss is named after. A member the admin
    /// would not take onto Moss never holds it (ADR 0059).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) room_secret: Option<super::room_secret::RoomSecret>,
}

pub struct PrivateGroupRuntime {
    // The one moss node this process runs. Every group is a room on it, not a
    // node of its own — see `shared_node` for why more than one is actively
    // harmful.
    pub(super) shared_node: Arc<SharedMossNode>,
    /// The path group rooms take: Moss, or Tor to each member (ADR 0059).
    pub(super) rooms: Arc<dyn DmTransport>,
    /// A test net carries the frames itself, not the Moss callback.
    pub(super) inbound_from_rooms: bool,
    pub(super) groups: ConversationRuntime<GroupSession>,
    pub(super) wake: crate::conversation::wake::WakeSetup,
    /// Leaves the members who stay have not confirmed yet; see `departure`.
    pub(super) departures: Vec<super::departure::Departure>,
}

#[cfg(test)]
#[path = "wire_types_tests.rs"]
mod tests;
