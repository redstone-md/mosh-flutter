//! A group's room belongs to whoever still needs it: the group's session, or
//! the held leaves of the group. A rejoin puts a session beside the held
//! leave of the leaf it left, and the room closes with the last of them.

use super::*;

impl PrivateGroupRuntime {
    /// The group's room, opened unless a session or a held leave has it open.
    pub(in crate::private_group_runtime) fn open_group_room(
        &mut self,
        mesh_id: &str,
        group_id: &str,
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<Arc<MossNode>, PrivateGroupError> {
        if let Some(node) = self.group_room(group_id, mesh_id) {
            return Ok(node);
        }
        let node = runtime::open_room(
            &self.shared_node,
            mesh_id,
            &group_channels(group_id),
            listen_port,
            static_peer,
        )
        .map_err(PrivateGroupError::Moss)?;
        node.announce_in(mesh_id);
        Ok(node)
    }

    /// Close the room for a caller that has let go of it, unless a session or
    /// a held leave of the group still needs it.
    pub(in crate::private_group_runtime) fn close_group_room(
        &self,
        group_id: &str,
        node: &MossNode,
        mesh_id: &str,
    ) {
        if self.group_room(group_id, mesh_id).is_some() {
            return;
        }
        runtime::close_room(
            &self.shared_node,
            node,
            mesh_id,
            &group_channels(group_id),
            &format!("{KIND} {group_id}"),
        );
    }

    /// The room of `group_id` on `mesh_id` that someone here has open.
    fn group_room(&self, group_id: &str, mesh_id: &str) -> Option<Arc<MossNode>> {
        let session = self.groups.get(group_id);
        let session = session.map(|session| (&session.mesh_id, &session.node));
        let mut held = self.departures.iter();
        let held = held
            .find(|held| held.record.group_id == group_id)
            .map(|held| (&held.record.mesh_id, &held.node));
        let (_, node) = session.or(held).filter(|(mesh, _)| *mesh == mesh_id)?;
        Some(Arc::clone(node))
    }
}
