//! Inbound routing and group protocol service.

use super::*;

impl PrivateGroupRuntime {
    /// One native protocol turn; snapshots and read markers remain UI-owned.
    pub(crate) fn service(&mut self) -> Result<(), PrivateGroupError> {
        self.drain_inbound()?;
        self.groups.persist_tail()?;
        Ok(())
    }

    pub(super) fn drain_inbound(&mut self) -> Result<(), PrivateGroupError> {
        let inbound = self.inbound();
        self.drain_directed_history();
        for message in inbound {
            self.route_inbound(message);
        }
        let now = now_ms();
        let history_ready: Vec<String> = self
            .groups
            .values_mut()
            .filter_map(|session| session.upkeep(now))
            .collect();
        self.sync_group_history(&history_ready);
        self.pump_departures();
        // Here and not in `service`: off Android only the UI's polls and
        // sends drain, and a sender must wake members on every platform.
        self.pump_wake(now);
        Ok(())
    }

    /// Hands one frame to its group. A single bad frame must never abort
    /// the drain, which would also fail the caller (send/poll/list drain
    /// first). After a restart the in-memory dedup set is empty, so the mesh
    /// re-delivers already-consumed MLS messages whose decrypt fails
    /// ("secret deleted for forward secrecy"); it is dropped, as the DM
    /// runtime does.
    fn route_inbound(&mut self, message: MossReceivedMessage) {
        let Some(group_id) = channel_group_id(&message.channel).map(str::to_string) else {
            return;
        };
        self.hear_departure_answer(&message);
        let Some(session) = self.groups.get_mut(&group_id) else {
            return;
        };
        if let Err(error) = session.handle_moss_message(message) {
            warn(
                kinds::FRAME,
                &group_id,
                "dropping inbound group frame",
                error,
            );
        }
    }

    fn sync_group_history(&mut self, ready: &[String]) {
        // An imported suffix can acknowledge only an already durable live tail.
        if self.groups.persist_tail().is_err() {
            return;
        }
        let mut imported = Vec::new();
        for id in ready {
            let session = self.groups.get_mut(id).expect("open history-ready group");
            let before = session.messages.len();
            if let Err(error) = session.sync_history(now_ms()) {
                warn(
                    kinds::FRAME,
                    &session.group_id,
                    "group history deferred",
                    error,
                );
            }
            // A successful import stays durable even if its next Pull fails.
            if session.messages.len() > before {
                imported.push(session.group_id.clone());
            }
        }
        for id in imported {
            self.groups.acknowledge_history(&id);
        }
    }
}

impl GroupSession {
    /// Where the group's room is and who may reach whom: a member that left
    /// takes the room secret along, and a trust change elsewhere moves the
    /// room even when the group has nothing to send.
    fn keep_routes(&mut self, now: u64) {
        self.keep_room_secret();
        self.describe_members();
        // An invitation may reach someone who hides from the admin, and
        // only the admin's onion takes that KeyPackage.
        if self.acting_admin() {
            self.rooms.demand();
        }
        self.tell_routes(now);
    }

    /// One turn of the group's own upkeep after the inbound frames. Answers
    /// the group's id when its history may sync now.
    fn upkeep(&mut self, now: u64) -> Option<String> {
        self.keep_routes(now);
        if let Err(error) = self.retry_pending_join() {
            warn(
                kinds::FRAME,
                &self.group_id,
                "group admission retry deferred",
                error,
            );
        }
        if let Err(error) = self.apply_deletions() {
            warn(
                kinds::PERSIST,
                &self.group_id,
                "group deletion sync deferred",
                error,
            );
            return None;
        }
        let _ = self.sync_deletions(now);
        let _ = self.sync_plus(now);
        self.pump_attachment_requests();
        // ADR 0005: a roster change may legitimize lag-buffered commits.
        self.sync_roster_state(now);
        if let Err(error) = self.sync_names() {
            warn(
                kinds::FRAME,
                &self.group_id,
                "group name sync failed",
                error,
            );
        }
        Some(self.group_id.clone())
    }
}

/// A repeating warning about one group.
fn warn(kind: &str, group_id: &str, what: &str, error: impl std::fmt::Display) {
    dlog::write_repeating(LogLevel::Warn, kind, group_id, &format!("{what}: {error}"));
}
