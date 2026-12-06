//! How an org runtime is built and where its frames come from: on its own
//! Moss rooms for the loopback suites, or behind the route policy chats and
//! groups use (ADR 0059).

use super::*;

impl OrgRuntime {
    pub fn from_shared(moss: Arc<MossFfiRuntime>, persistence: Option<Arc<Persistence>>) -> Self {
        Self::from_shared_node(SharedMossNode::new(moss), persistence)
    }

    /// Every room on Moss, the way the loopback suites run. `from_shared`
    /// mints a private holder, which is what tests running two peers in one
    /// process need.
    pub fn from_shared_node(
        shared_node: Arc<SharedMossNode>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        let rooms = MossDmTransport::new(Arc::clone(&shared_node));
        Self::routed(shared_node, rooms, persistence)
    }

    /// The constructor a real client uses: every runtime in the process is
    /// handed the SAME holder, so orgs share their node with DMs, channels
    /// and groups, and the same route policy, so an org with a stranger in
    /// it stays off Moss.
    pub fn routed(
        shared_node: Arc<SharedMossNode>,
        rooms: Arc<dyn DmTransport>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        // Claim the org control channels before any node of ours can start;
        // see `crate::inbox`.
        org_inbox();
        Self {
            shared_node,
            rooms,
            inbound_from_rooms: false,
            persistence,
            orgs: HashMap::new(),
        }
    }

    /// A runtime on a test net that carries the frames itself.
    #[cfg(test)]
    pub(crate) fn on_net(
        shared_node: Arc<SharedMossNode>,
        rooms: Arc<dyn DmTransport>,
        persistence: Option<Arc<Persistence>>,
    ) -> Self {
        let mut runtime = Self::routed(shared_node, rooms, persistence);
        runtime.inbound_from_rooms = true;
        runtime
    }

    pub(super) fn drain_inbound(&mut self) {
        let mut inbound = org_inbox().drain();
        if self.inbound_from_rooms {
            inbound.extend(
                self.rooms
                    .drain()
                    .into_iter()
                    .filter(|frame| is_org_channel(&frame.channel)),
            );
        }
        for message in inbound {
            let persistence = self.persistence.clone();
            if let Some(session) = self
                .orgs
                .values_mut()
                .find(|s| s.control_channel == message.channel)
            {
                session.ingest_payload(persistence.as_deref(), &message.payload);
            }
        }
    }

    /// Takes the org's room down and lets go of the node. The room stays
    /// while another listed org still gossips on the same mesh.
    pub(super) fn close_org_room(&self, session: &OrgSession) {
        if !self.orgs.values().any(|org| org.mesh_id == session.mesh_id) {
            session.close_room();
        }
        self.shared_node.release();
    }
}
