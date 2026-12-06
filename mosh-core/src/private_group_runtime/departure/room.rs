//! A group's room belongs to whoever still needs it: the group's session, or
//! the held leaves of the group. A rejoin puts a session beside the held
//! leave of the leaf it left, and the room closes with the last of them.
//!
//! Holding a room means holding the node (the account signs with it) and
//! asking the transport for the room. The transport decides whether the
//! room is on Moss (ADR 0059).

use super::*;
use crate::private_group_runtime::session::GroupRoom;

impl PrivateGroupRuntime {
    /// The group's room, opened unless a session or a held leave has it open.
    pub(in crate::private_group_runtime) fn open_group_room(
        &mut self,
        mesh_id: &str,
        group_id: &str,
        listen_port: u16,
        static_peer: Option<String>,
    ) -> Result<GroupRoom, PrivateGroupError> {
        if let Some(room) = self.group_room(group_id, mesh_id) {
            return Ok(room);
        }
        let node = self
            .shared_node
            .acquire(listen_port, static_peer.clone())
            .map_err(|error| PrivateGroupError::Moss(error.to_string()))?;
        let channels = group_channels(group_id);
        if let Err(error) = self
            .rooms
            .open_room(mesh_id, &channels, listen_port, static_peer)
        {
            self.shared_node.release();
            return Err(PrivateGroupError::Moss(error));
        }
        Ok(GroupRoom {
            node,
            rooms: Arc::clone(&self.rooms),
        })
    }

    /// Close the room for a caller that has let go of it, unless a session or
    /// a held leave of the group still needs it.
    pub(in crate::private_group_runtime) fn close_group_room(&self, group_id: &str, mesh_id: &str) {
        if self.group_room(group_id, mesh_id).is_some() {
            return;
        }
        let label = format!("{KIND} {group_id}");
        self.rooms
            .close_room(mesh_id, &group_channels(group_id), &label);
        self.shared_node.release();
    }

    /// The room of `group_id` on `mesh_id` that someone here has open.
    fn group_room(&self, group_id: &str, mesh_id: &str) -> Option<GroupRoom> {
        let session = self.groups.get(group_id);
        let session = session.map(|session| (&session.mesh_id, &session.node));
        let mut held = self.departures.iter();
        let held = held
            .find(|held| held.record.group_id == group_id)
            .map(|held| (&held.record.mesh_id, &held.room.node));
        let (_, node) = session.or(held).filter(|(mesh, _)| *mesh == mesh_id)?;
        Some(GroupRoom {
            node: Arc::clone(node),
            rooms: Arc::clone(&self.rooms),
        })
    }
}
