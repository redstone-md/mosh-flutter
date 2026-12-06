//! How a group runtime is built: on its own Moss rooms for the loopback
//! suites, or behind the route policy chats use (ADR 0059).

use super::*;

impl PrivateGroupRuntime {
    /// Test/probe constructor shape kept for symmetry with the DM runtime's
    /// `from_shared`; the api facade builds groups through `from_shared_node`.
    #[allow(dead_code)]
    pub fn from_shared(
        moss: Arc<MossFfiRuntime>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        Self::from_shared_node(SharedMossNode::new(moss), attachment_store, persistence)
    }

    /// Every room on Moss, the way the loopback suites run. `from_shared`
    /// mints a private holder, which is what tests running two peers in one
    /// process need.
    pub fn from_shared_node(
        shared_node: Arc<SharedMossNode>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        let rooms = MossDmTransport::new(Arc::clone(&shared_node));
        Self::routed(shared_node, rooms, attachment_store, persistence)
    }

    /// The constructor a real client uses: every runtime in the process is
    /// handed the SAME holder, so groups share their node with DMs, channels
    /// and orgs, and the same route policy as chats, so a group with a
    /// stranger in it stays off Moss (ADR 0059).
    pub fn routed(
        shared_node: Arc<SharedMossNode>,
        rooms: Arc<dyn DmTransport>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        // Claim the group channels before any node of ours can start; see
        // `crate::inbox`.
        group_inbox();
        Self {
            shared_node,
            rooms,
            inbound_from_rooms: false,
            groups: ConversationRuntime::new(attachment_store, persistence, GROUP_HISTORY),
            wake: Default::default(),
            departures: Vec::new(),
        }
    }

    /// A runtime on a test net that carries the frames itself.
    #[cfg(test)]
    pub(crate) fn on_net(
        shared_node: Arc<SharedMossNode>,
        rooms: Arc<dyn DmTransport>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        let mut runtime = Self::routed(shared_node, rooms, attachment_store, persistence);
        runtime.inbound_from_rooms = true;
        runtime
    }

    /// Frames that arrived for groups since the last turn.
    pub(super) fn inbound(&self) -> Vec<MossReceivedMessage> {
        let mut frames = group_inbox().drain();
        if self.inbound_from_rooms {
            for frame in self.rooms.drain() {
                // The net stands in for Tor's filing of a history frame.
                if is_history_channel(&frame.channel) {
                    crate::conversation::recovery::transport::offer_from_tor(&frame.payload);
                } else {
                    frames.push(frame);
                }
            }
        }
        frames
    }
}
