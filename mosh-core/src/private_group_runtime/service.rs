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
        self.drain_directed_history();
        for message in self.inbound() {
            if message.channel.starts_with(HISTORY_CHANNEL_PREFIX) {
                if crate::api::background::history_execution_allowed() {
                    self.receive_directed_history(None, &message.payload);
                }
                continue;
            }
            let group_id = match channel_group_id(&message.channel) {
                Some(gid) => gid.to_string(),
                None => continue,
            };
            self.hear_departure_answer(&message);
            if let Some(session) = self.groups.get_mut(&group_id) {
                // A single bad inbound frame must never abort the drain — it
                // would also fail the caller (send/poll/list drain first). After
                // a restart the in-memory dedup set is empty, so the mesh
                // re-delivers already-consumed MLS messages whose decrypt fails
                // ("secret deleted for forward secrecy"); drop and keep going,
                // mirroring the DM runtime.
                if let Err(error) = session.handle_moss_message(message) {
                    dlog::write_repeating(
                        LogLevel::Warn,
                        kinds::FRAME,
                        &group_id,
                        &format!("dropping inbound group frame: {error}"),
                    );
                }
            }
        }
        let mut history_ready = Vec::new();
        for session in self.groups.values_mut() {
            // A trust change elsewhere moves the room even when the group
            // has nothing to send.
            session.describe_members();
            // An invitation may reach someone who hides from the admin, and
            // only the admin's onion takes that KeyPackage.
            if session.acting_admin() {
                session.rooms.demand();
            }
            session.tell_routes(now_ms());
            if let Err(error) = session.retry_pending_join() {
                dlog::write_repeating(
                    LogLevel::Warn,
                    kinds::FRAME,
                    &session.group_id,
                    &format!("group admission retry deferred: {error}"),
                );
            }
            if let Err(error) = session.apply_deletions() {
                dlog::write_repeating(
                    LogLevel::Warn,
                    kinds::PERSIST,
                    &session.group_id,
                    &format!("group deletion sync deferred: {error}"),
                );
                continue;
            }
            let _ = session.sync_deletions(now_ms());
            let _ = session.sync_plus(now_ms());
            session.pump_attachment_requests();
            // ADR 0005: a roster change may legitimize lag-buffered commits.
            session.sync_roster_state(now_ms());
            if let Err(error) = session.sync_names() {
                dlog::write_repeating(
                    LogLevel::Warn,
                    kinds::FRAME,
                    &session.group_id,
                    &format!("group name sync failed: {error}"),
                );
            }
            history_ready.push(session.group_id.clone());
        }
        self.sync_group_history(&history_ready);
        self.pump_departures();
        // Here and not in `service`: off Android only the UI's polls and
        // sends drain, and a sender must wake members on every platform.
        self.pump_wake(now_ms());
        Ok(())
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
                dlog::write_repeating(
                    LogLevel::Warn,
                    kinds::FRAME,
                    &session.group_id,
                    &format!("group history deferred: {error}"),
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
