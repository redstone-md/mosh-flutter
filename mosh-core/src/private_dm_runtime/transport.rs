//! The one door a DM's frames go through.
//!
//! A session never touches moss. It hands frames to a [`DmTransport`], asks it
//! to reach a peer, and asks how that peer is reachable right now. The app
//! runs [`RoutedDmTransport`], which puts the shared moss node and Tor behind
//! one route policy (ADR 0058); a test wires two runtimes together through
//! [`MemoryNet`] and decides which frames get through.
//!
//! A session names its counterpart by [`AccountId`], never by where its node
//! is. Each transport turns an account into a route in one place (ADR 0057):
//! [`MossDmTransport`] in `moss/route.rs`, the memory net in its directory.
//!
//! `publish` answers "the transport took the frame", never "the peer has it".
//! A second transport behind this trait (the paid mailbox) will accept a frame
//! for a peer that is offline, so nothing here may assume a live counterpart.

use serde::{Deserialize, Serialize};

use super::wire::channel_session_id;
use crate::account_id::AccountId;
use crate::conversation::mesh::MeshInfo;
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
use flutter_rust_bridge::frb;

mod call_packets;
pub mod call_path;
mod contact_routes;
mod moss;
mod node_addressing;
mod route_policy;
mod routed;
pub mod tor;
pub use call_packets::CallPackets;
pub use call_path::{
    CallOnion, CallPathControl, CallPaths, CallRoute, CallRouteKind, FastRouteError, FastTokens,
    OnionHop, PathSignal, RendezvousAddress, RouteRefusal,
};
pub use contact_routes::ContactRoutes;
pub use moss::MossDmTransport;
pub use node_addressing::NodeAddressing;
pub use route_policy::{RoutePolicy, SiblingHolds};
pub use routed::{AnonymitySettings, RoutedDmTransport};
pub use tor::{bridge_transports, TorDirs, TorDmTransport, TorPhase, TorStatus};

/// How the counterpart is reachable through the transport right now.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerTransport {
    Direct,
    /// Through moss's own network relay. Still end to end: the relay sees only
    /// ciphertext.
    Relayed,
    /// Not reachable, or the peer is not known yet.
    None,
    /// Through Tor, to the counterpart's onion service. Neither side learns
    /// the other's IP.
    Tor,
}

/// What a session knows about the counterpart of its room: every account
/// that speaks for it (the counterpart and its linked devices), its onion
/// address, and whether the user lets it have a direct path. A transport
/// with a route policy picks the path from this; the others ignore it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counterpart {
    pub accounts: Vec<AccountId>,
    pub onion: Option<OnionAddress>,
    pub trusted: bool,
    /// Where the chat meets on Moss while its route is direct.
    pub moss: ChatRoom,
}

/// The Moss room of a chat with one counterpart. The invitation names the
/// handshake's room, so anyone holding it could watch that room; once the
/// chat connected it meets only in a room named after a secret the
/// handshake handed on (ADR 0058).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ChatRoom {
    /// The room the invitation names, for the handshake and for a chat
    /// that has no secret yet.
    #[default]
    Invited,
    /// Speaking in the invited room while already hearing in the secret
    /// one, so the side that moves first is heard.
    Moving(String),
    /// Only the room the secret names.
    Secret(String),
    /// A device still joining the chat: it hears it from its sibling.
    Off,
}

impl ChatRoom {
    /// The room frames go to; `invited` is the room the invitation names.
    pub fn speak<'a>(&'a self, invited: &'a str) -> Option<&'a str> {
        match self {
            Self::Invited | Self::Moving(_) => Some(invited),
            Self::Secret(name) => Some(name),
            Self::Off => None,
        }
    }

    /// A second room only heard in, while the chat moves.
    pub fn hear(&self) -> Option<&str> {
        match self {
            Self::Moving(name) => Some(name),
            _ => None,
        }
    }
}

/// One other member of a room with many (a group, an org): its account and,
/// once it said so, its onion address and whether it keeps the room off
/// Moss. Trust is each member's own, so one that hides from someone else in
/// the room hears a frame only when it reaches it on its own (ADR 0059).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMember {
    pub account: AccountId,
    pub onion: Option<OnionAddress>,
    pub off_moss: bool,
}

impl RoomMember {
    /// A member not known to keep the room off Moss.
    pub fn new(account: AccountId, onion: Option<OnionAddress>) -> Self {
        Self {
            account,
            onion,
            off_moss: false,
        }
    }
}

/// Who else is in a room with many members, as far as its session knows.
/// `complete` is false while some member is not known by account yet: such a
/// room cannot be judged trusted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoomMembers {
    pub members: Vec<RoomMember>,
    pub complete: bool,
    /// The name the room goes by on Moss, known only to its members. Without
    /// one the room is never joined on Moss and its frames reach each member
    /// on its own (ADR 0059).
    pub moss_room: Option<String>,
}

impl RoomMembers {
    /// `members` named one by one, each reached on its own rather than in
    /// a Moss room: a frame for one member alone, or for every member
    /// before they share a room.
    pub fn each(members: impl IntoIterator<Item = RoomMember>) -> Self {
        Self {
            members: members.into_iter().collect(),
            complete: true,
            moss_room: None,
        }
    }
}

/// Why the transport did not take a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// Nobody to hand the frame to. The normal state before the mesh forms; a
    /// frame that repeats on its own cadence ignores it, a queued message
    /// waits.
    NoPeers(String),
    Other(String),
}

impl std::fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPeers(message) | Self::Other(message) => write!(formatter, "{message}"),
        }
    }
}

pub trait DmTransport: Send + Sync {
    /// Put a session's room on the transport and listen on its channels.
    fn open_room(
        &self,
        room: &str,
        channels: &[String],
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<(), String>;

    /// The inverse of [`DmTransport::open_room`]. `label` names the session
    /// in a log line.
    fn close_room(&self, room: &str, channels: &[String], label: &str);

    /// Keeps open `room` hearing, but stops telling its members where this
    /// node runs until it is opened again. Only a transport that announces
    /// its node in rooms has anything to stop.
    fn quiet_room(&self, _room: &str) {}

    /// Hand one frame to the transport. `Ok` means the transport accepted it,
    /// not that anyone received it.
    fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> Result<(), PublishError>;

    /// Ask the transport to reach this account. Non-blocking: the transport
    /// keeps trying on its own once asked.
    fn connect_peer(&self, peer: &AccountId) -> Result<(), String>;

    /// Complete authenticated room recipients, or empty to restore automatic
    /// discovery. Optional for transports without topic rendezvous.
    fn set_room_known_peers(&self, _room: &str, _peers: &[AccountId]) -> Result<(), String> {
        Ok(())
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport;

    /// An authenticated frame of `peer` just arrived, so it is there now. A
    /// transport that redials a lost peer on a backoff tries again at once.
    fn peer_heard(&self, _peer: &AccountId) {}

    /// Tell the transport who `room`'s counterpart is. Called before every
    /// outbound frame of the room's session, so a route never lags the
    /// facts it is chosen from.
    fn note_counterpart(&self, _room: &str, _counterpart: &Counterpart) {}

    /// Something needs this transport's network now: an anonymous chat, a
    /// contact route, the "always anonymous" switch. A transport that runs
    /// only on demand (Tor) starts; one that is always on ignores it.
    fn demand(&self) {}

    /// This installation's onion address, once its onion service exists.
    fn local_onion(&self) -> Option<OnionAddress> {
        None
    }

    /// How `peer` is reachable according to one mesh report, so every peer
    /// judged against it is judged against the same moment.
    fn reach_in(&self, peer: &AccountId, info: &MeshInfo) -> PeerTransport;

    /// Contact address routes, when this transport can carry them
    /// (ADR 0056).
    fn contact_routes(&self) -> Option<&dyn ContactRoutes> {
        None
    }

    /// Signs `payload` with this installation's identity, which is what an
    /// opener proves to the owner of a contact address.
    fn sign_as_installation(
        &self,
        _context: &crate::org_envelope::OrgContext,
        _payload: &[u8],
    ) -> Result<crate::org_envelope::OrgSigned, String> {
        Err("transport has no identity".into())
    }

    /// This installation's own account, once its identity is loaded.
    fn local_account(&self) -> Option<AccountId>;

    /// A production transport binds an invitation to its actual identity.
    /// Transports without identity keys retain fingerprint-only invitations;
    /// those cannot be offered as an authenticated group member.
    fn authenticate_invite(
        &self,
        invite: &str,
        _crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<String, String> {
        Ok(invite.to_string())
    }

    fn authenticate_key_package(
        &self,
        _payload: &[u8],
        _mesh: &str,
        _crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn mesh_info(&self) -> Option<MeshInfo>;

    /// The stream fast path (spec #8): one framed blob frame to this peer
    /// over a direct stream (Moss's attachment stream, a Tor stream). A
    /// transport that cannot stream answers refused and the carrier falls
    /// back to the room wire, which is exactly the mixed-version behavior.
    fn send_to_peer_stream(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        let _ = (peer, payload);
        Err(STREAMS_UNSUPPORTED.to_string())
    }

    /// Existing framed DM/device messages may use the encrypted packet carrier
    /// when a relay cannot carry streams. Alternate transports retain streams.
    fn send_to_peer_frame(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        self.send_to_peer_stream(peer, payload)
    }

    /// Every frame that arrived since the last call.
    fn drain(&self) -> Vec<MossReceivedMessage>;

    /// The route policy, when this transport decides routes (the routed
    /// one). `dyn DmTransport` answers for a transport without one.
    fn route_policy(&self) -> Option<&dyn RoutePolicy> {
        None
    }

    /// Node addresses, when this transport runs a Moss node.
    fn node_addressing(&self) -> Option<&dyn NodeAddressing> {
        None
    }

    /// Call media packets, when this transport runs a Moss node.
    fn call_packets(&self) -> Option<&dyn CallPackets> {
        None
    }

    /// How calls reach each counterpart, when this transport decides it
    /// (the routed one). Without it a call goes the one way there is.
    fn call_paths(&self) -> Option<&dyn CallPathControl> {
        None
    }
}

const STREAMS_UNSUPPORTED: &str = "transport has no stream fast path";

/// How the node `node_id` is reachable according to one mesh report. The
/// shared node connects network-wide, so the counts say nothing about one
/// counterpart; only a row in `peer_details` does.
pub fn reach_of(node_id: &str, info: &MeshInfo) -> PeerTransport {
    match info.peer_details.iter().find(|peer| peer.id == node_id) {
        Some(peer) if peer.relayed => PeerTransport::Relayed,
        Some(_) => PeerTransport::Direct,
        None => PeerTransport::None,
    }
}

pub(crate) fn is_private_dm_inbound(channel: &str) -> bool {
    is_directed_dm_channel(channel)
        // Stream-delivered frames (spec #8): the carrier deframes them in
        // drain, so the runtime sees the ordinary blob/data/control channel
        // inside — but the queue has to claim the frame when it lands.
        || crate::stream_transport::is_stream_inbound(channel)
        || crate::contact_address::is_contact_channel(channel)
}

pub(crate) fn is_directed_dm_channel(channel: &str) -> bool {
    channel_session_id(channel).is_some() || channel == super::devices::DEVICE_CHANNEL
}

/// The channel a call packet from `sender` is filed under once its sender is
/// known by account.
pub(crate) fn call_packet_channel(sender: &AccountId) -> String {
    format!("{}{sender}", crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX)
}

#[cfg(test)]
pub mod memory;

#[cfg(test)]
mod tests;
