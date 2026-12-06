//! The production DM transport: the one Moss node this process runs.

use std::sync::Arc;

use super::{
    call_packet_channel, is_private_dm_inbound, reach_of, CallPackets, DmTransport, NodeAddressing,
    PeerTransport, PublishError,
};
use crate::account_id::AccountId;
use crate::conversation::mesh::{self, MeshInfo};
use crate::conversation::runtime;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::inbox;
use crate::moss_ffi::MossReceivedMessage;
use crate::node_addresses::NodeAddress;
use crate::shared_node::SharedMossNode;
use ed25519_dalek::SigningKey;

mod onion;
mod route;
use onion::MossCallOnion;
use route::node_of;

fn packet_inbox() -> &'static inbox::Inbox {
    static INBOX: std::sync::OnceLock<inbox::Inbox> = std::sync::OnceLock::new();
    INBOX.get_or_init(|| {
        inbox::register_bounded(
            |channel| channel.starts_with(crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX),
            512,
            2027,
        )
    })
}

/// The DM's own inbound queue, claimed once for the process. Two DM runtimes
/// in one process (the two peers a moss loopback test runs) share it.
fn dm_inbox() -> &'static inbox::Inbox {
    static INBOX: std::sync::OnceLock<inbox::Inbox> = std::sync::OnceLock::new();
    INBOX.get_or_init(|| {
        inbox::register_bounded(
            is_private_dm_inbound,
            256,
            crate::stream_transport::MAX_FRAMED_BYTES,
        )
    })
}

const NODE_DOWN: &str = "moss node is not running";

/// The production transport: the one moss node this process runs. It never
/// keeps the node handle. The holder refcounts it per open room, and a handle
/// kept here would outlive the last room and keep a second node from being
/// the only one.
pub struct MossDmTransport {
    pub(super) shared_node: Arc<SharedMossNode>,
    onion: Arc<MossCallOnion>,
}

impl MossDmTransport {
    pub fn new(shared_node: Arc<SharedMossNode>) -> Arc<Self> {
        // Claim the DM channels before any node can start: a frame that
        // lands before its owner is registered goes to the unclaimed tail,
        // and no drain will ever see it.
        dm_inbox();
        Arc::new(Self {
            onion: MossCallOnion::new(Arc::clone(&shared_node)),
            shared_node,
        })
    }

    pub(super) fn node(&self) -> Result<Arc<crate::moss_ffi::MossNode>, String> {
        self.shared_node
            .current()
            .ok_or_else(|| NODE_DOWN.to_string())
    }

    /// The account key this installation signs as. It does not need the
    /// node: an untrusted chat's room is on Tor, and nothing may start a node
    /// for it (ADR 0058). With no node up it comes from the store, the same
    /// key a node loads; a process without a store has only its node's.
    fn account_signer(&self) -> Result<SigningKey, String> {
        match self.node() {
            Ok(node) => Ok(node.account_signer().clone()),
            Err(down) => crate::account_key::stored_signer()?.ok_or(down),
        }
    }
}

impl DmTransport for MossDmTransport {
    fn sign_as_installation(
        &self,
        context: &crate::org_envelope::OrgContext,
        payload: &[u8],
    ) -> Result<crate::org_envelope::OrgSigned, String> {
        Ok(crate::org_envelope::sign(
            &self.account_signer()?,
            context,
            payload,
        ))
    }

    fn send_to_peer_frame(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        let node = self.node()?;
        let peer_id = &node_of(&node, peer)?;
        if self.reach(peer) == PeerTransport::Relayed {
            return node
                .send_to_peer(peer_id, payload)
                .map_err(|error| error.to_string());
        }
        match node.send_stream(
            peer_id,
            crate::stream_transport::ATTACHMENT_STREAM_ID,
            payload,
        ) {
            Ok(()) => Ok(()),
            // Missing stream support or an explicit pre-send refusal is safe
            // to retry on packets. Other failures may have partially sent.
            Err(crate::moss_ffi::MossFfiError::Symbol(_))
            | Err(crate::moss_ffi::MossFfiError::Operation { code: -6, .. }) => node
                .send_to_peer(peer_id, payload)
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        }
    }
    fn set_room_known_peers(&self, room: &str, peers: &[AccountId]) -> Result<(), String> {
        let node = self.node()?;
        // A peer without a known node cannot be named, so an incomplete set
        // goes back to automatic discovery rather than leaving one out.
        let nodes = peers
            .iter()
            .map(|peer| node.node_of(peer))
            .collect::<Option<Vec<String>>>()
            .unwrap_or_default();
        node.set_room_known_peers(room, &nodes)
            .map_err(|error| error.to_string())
    }

    fn authenticate_key_package(
        &self,
        payload: &[u8],
        mesh: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<Option<String>, String> {
        super::super::admission_authentication::sign_key_package(
            &self.account_signer()?,
            crypto,
            mesh,
            payload,
        )
        .map(Some)
    }
    fn open_room(
        &self,
        room: &str,
        channels: &[String],
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<(), String> {
        // A DM room is on Moss only while its route is direct, so its
        // members are exactly the ones a trusted contact's MLS frame reaches.
        runtime::open_room(&self.shared_node, room, channels, listen_port, static_peer)
            .map(|node| node.announce_in(room))
    }

    fn quiet_room(&self, room: &str) {
        if let Ok(node) = self.node() {
            node.quiet_in(room);
        }
    }

    fn close_room(&self, room: &str, channels: &[String], label: &str) {
        match self.node() {
            Ok(node) => runtime::close_room(&self.shared_node, &node, room, channels, label),
            Err(error) => dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                label,
                &format!("could not close its room: {error}"),
            ),
        }
    }

    fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> Result<(), PublishError> {
        let node = self.node().map_err(PublishError::Other)?;
        node.publish_room(room, channel, payload)
            .map_err(|error| match error.is_no_peers() {
                true => PublishError::NoPeers(error.to_string()),
                false => PublishError::Other(error.to_string()),
            })
    }

    /// A peer whose node is not known yet has nothing to dial. The request
    /// stands: once the peer announces a node, `learn_address` says it
    /// moved and the session asks again.
    fn connect_peer(&self, peer: &AccountId) -> Result<(), String> {
        let node = self.node()?;
        match node.node_of(peer) {
            Some(target) => node
                .connect_to_peer(&target)
                .map_err(|error| error.to_string()),
            None => Ok(()),
        }
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport {
        self.mesh_info()
            .map_or(PeerTransport::None, |info| self.reach_in(peer, &info))
    }

    fn reach_in(&self, peer: &AccountId, info: &MeshInfo) -> PeerTransport {
        self.node()
            .ok()
            .and_then(|node| node.node_of(peer))
            .map_or(PeerTransport::None, |node| reach_of(&node, info))
    }

    fn local_account(&self) -> Option<AccountId> {
        let signer = self.account_signer().ok()?;
        Some(AccountId::of_signer(&signer))
    }

    fn authenticate_invite(
        &self,
        invite: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<String, String> {
        super::super::invite_ownership::sign_invite(invite, &self.account_signer()?, crypto)
    }

    fn mesh_info(&self) -> Option<MeshInfo> {
        let node = self.node().ok()?;
        mesh::mesh_info(&node)
    }

    fn send_to_peer_stream(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        let node = self.node()?;
        // SendStream starts its reader and refuses an unknown peer without
        // discovering it. The retained connect request handles discovery;
        // OpenStream here could block the runtime on a stale route for 20 s.
        // Relay sends still wait for Moss's bounded relay result.
        node.send_stream(
            &node_of(&node, peer)?,
            crate::stream_transport::ATTACHMENT_STREAM_ID,
            payload,
        )
        .map_err(|error| error.to_string())
    }

    fn drain(&self) -> Vec<MossReceivedMessage> {
        dm_inbox()
            .drain()
            .into_iter()
            .map(|message| {
                // Stream-delivered frames arrive under the reserved
                // moss-stream/<peer> channel with the real blob channel
                // inside; peel the framing here so the runtime's route_frame
                // sees the ordinary channel naming. Room frames pass as-is —
                // `ingest` is identity for them (no reserved prefix, no
                // re-file).
                crate::stream_transport::passthrough_or_deframe(message)
            })
            .collect()
    }

    fn node_addressing(&self) -> Option<&dyn NodeAddressing> {
        Some(self)
    }

    fn call_packets(&self) -> Option<&dyn CallPackets> {
        Some(self)
    }
}

impl NodeAddressing for MossDmTransport {
    fn local_address(&self) -> Option<NodeAddress> {
        self.node().ok()?.network_address()
    }

    fn learn_address(&self, account: &AccountId, address: NodeAddress) -> bool {
        crate::node_addresses::book().learn(account, address)
    }

    fn rotate_address(&self) {
        if let Ok(node) = self.node() {
            node.rotate_network_id();
        }
    }
}

impl CallPackets for MossDmTransport {
    fn enable_call_packets(&self) -> Result<(), String> {
        packet_inbox();
        self.node()?
            .set_packet_callback()
            .map_err(|error| error.to_string())
    }

    fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let node = self.node()?;
        node.send_to_peer(&node_of(&node, peer)?, packet)
            .map_err(|error| error.to_string())
    }

    fn call_onion(&self) -> Option<Arc<dyn super::CallOnion>> {
        Some(self.onion.clone())
    }

    /// A packet from a node no account announced, or from a rendezvous no
    /// call opened a route to, is nobody's, so it is dropped: a call only
    /// takes media from the account it rings.
    fn drain_call_packets(&self) -> Vec<MossReceivedMessage> {
        let packets = packet_inbox().drain();
        let Ok(node) = self.node() else {
            return Vec::new();
        };
        packets
            .into_iter()
            .filter_map(|packet| {
                let sender = packet
                    .channel
                    .strip_prefix(crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX)?;
                let account = node
                    .account_of(sender)
                    .or_else(|| self.onion.account_of(sender))?;
                Some(MossReceivedMessage {
                    channel: call_packet_channel(&account),
                    payload: packet.payload,
                })
            })
            .collect()
    }
}
