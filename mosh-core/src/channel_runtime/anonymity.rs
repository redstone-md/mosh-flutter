//! Public channels under "always anonymous" (MOSH-173).

use super::*;

impl ChannelRuntime {
    /// Follows "always anonymous": on, every channel's room leaves Moss and
    /// the channels go quiet, as a public channel cannot tell a stranger
    /// from a friend; off, the rooms come back. The node moves after this.
    pub fn follow_anonymity(&mut self, hidden: bool) {
        if std::mem::replace(&mut self.rooms_hidden, hidden) == hidden {
            return;
        }
        for session in self.channels.values() {
            let topics = [session.topic.clone(), session.blob_topic.clone()];
            let label = format!("{KIND} {}", session.name);
            if hidden {
                runtime::leave_room(&session.node, &session.mesh_id, &topics, &label);
            } else if let Err(error) = runtime::join_room(&session.node, &session.mesh_id, &topics)
            {
                dlog::write(LogLevel::Warn, kinds::ROOM, &label, &error);
            }
        }
    }
}
