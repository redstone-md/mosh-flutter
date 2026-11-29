//! A leave notice that found no member to take it. The group is gone from
//! this device, but its room stays open until someone is handed the notice:
//! with nobody told, the members who stay would keep the leaver for good.
//!
//! A notice is a self-removal proposal of the epoch it was made in. Members
//! that have moved to a later epoch by the time it reaches them drop it.

use super::pending_join::PublishRetry;
use super::*;

#[cfg(test)]
#[path = "departure_tests.rs"]
mod tests;

#[derive(Serialize, Deserialize)]
struct DepartureRecord {
    group_id: String,
    mesh_id: String,
    listen_port: u16,
    static_peer: Option<String>,
    /// Control frames still to hand over, as they go on the wire.
    notices: Vec<Vec<u8>>,
}

pub(crate) struct Departure {
    record: DepartureRecord,
    node: Arc<MossNode>,
    retry: PublishRetry,
}

impl Departure {
    /// What `session` owes the members it leaves; nothing before it joined.
    pub(super) fn of(session: &mut GroupSession) -> Result<Self, PrivateGroupError> {
        let notices = match session.joined {
            true => session.leave_notices()?,
            false => Vec::new(),
        };
        let stored = session.to_persisted_record();
        Ok(Self {
            record: DepartureRecord {
                group_id: stored.group_id,
                mesh_id: stored.mesh_id,
                listen_port: stored.listen_port,
                static_peer: stored.static_peer,
                notices,
            },
            node: Arc::clone(&session.node),
            retry: PublishRetry::default(),
        })
    }

    /// Hand over what is still owed. False while the room has nobody to take
    /// the next notice.
    pub(super) fn publish(&mut self) -> Result<bool, PrivateGroupError> {
        let channel = format!("{CONTROL_CHANNEL_PREFIX}{}", self.record.group_id);
        while let Some(notice) = self.record.notices.first() {
            match self
                .node
                .publish_room(&self.record.mesh_id, &channel, notice)
            {
                Ok(()) => self.record.notices.remove(0),
                Err(error) if error.is_no_peers() => return Ok(false),
                Err(error) => return Err(PrivateGroupError::Moss(error.to_string())),
            };
        }
        Ok(true)
    }

    /// One paced attempt; true once every notice has been handed over.
    fn retried(&mut self) -> bool {
        if !self.retry.due() {
            return false;
        }
        let result = self.publish();
        self.retry.attempted(!matches!(result, Ok(false)));
        result.unwrap_or_else(|error| {
            dlog::write_repeating(
                LogLevel::Warn,
                kinds::FRAME,
                &self.record.group_id,
                &format!("leave notice deferred: {error}"),
            );
            false
        })
    }
}

impl GroupSession {
    /// Everyone leaves the same way: MLS forbids committing your own
    /// removal, so a self-Remove proposal goes out and a member who stays
    /// commits it. For an ordinary member that is the admin; for the admin it
    /// is the successor (`should_commit_departure`); in an org group, the
    /// designated roster admin (`schedule_departure`).
    fn leave_notices(&mut self) -> Result<Vec<Vec<u8>>, PrivateGroupError> {
        self.cancel_pending_deletions()?;
        let own_fp = self.crypto.fingerprint();
        let name_state_proof_b64 = self.name_handoff_proof()?;
        let proposal_bytes = self.crypto.leave_proposal_bytes()?;
        let mut notices = vec![self.control_bytes(&ControlEnvelope::SelfRemove {
            group_id: self.group_id.clone(),
            from_fingerprint: own_fp.clone(),
            proposal_b64: encode(&proposal_bytes),
            name_state_proof_b64,
        })?];
        // Compatibility only. Clients that predate the tree-derived successor
        // still need to be told who takes over; newer ones ignore this frame
        // and read the commit instead.
        let successor = successor_of(self.crypto.member_fingerprints(), &own_fp);
        if let Some(next_admin) = successor.filter(|_| self.is_admin) {
            notices.push(self.control_bytes(&ControlEnvelope::AdminHandoff {
                group_id: self.group_id.clone(),
                from_fingerprint: own_fp,
                next_admin_fingerprint: next_admin,
            })?);
        }
        Ok(notices)
    }
}

impl PrivateGroupRuntime {
    /// Keep `departure` for later turns in place of its group, which leaves
    /// this device now. The group's room passes to the departure.
    pub(super) fn hold_departure(&mut self, departure: Departure) -> Result<(), PrivateGroupError> {
        if let Some(store) = self.groups.persistence() {
            let json = serde_json::to_vec(&departure.record)
                .map_err(|error| PrivateGroupError::Codec(error.to_string()))?;
            store.put_group_departure(&departure.record.group_id, &json)?;
        }
        self.forget_local_group(&departure.record.group_id);
        self.departures.push(departure);
        Ok(())
    }

    /// Try the held notices again, and close the rooms of those handed over.
    pub(super) fn pump_departures(&mut self) {
        let mut held = std::mem::take(&mut self.departures);
        held.retain_mut(|departure| {
            let over = departure.retried();
            if over {
                self.end_departure(departure);
            }
            !over
        });
        self.departures = held;
    }

    /// A rejoin takes the group's room: whatever notice is still held gets
    /// one last attempt, and the room closes for the join to open it anew.
    pub(super) fn abandon_departure(&mut self, group_id: &str) {
        let held = self.departures.iter();
        let at = held
            .map(|held| &held.record.group_id)
            .position(|id| id == group_id);
        if let Some(mut departure) = at.map(|at| self.departures.swap_remove(at)) {
            let _ = departure.publish();
            self.end_departure(&departure);
        }
        // A departure that could not resume in this run is only in the store.
        self.drop_departure_record(group_id);
    }

    /// Pick up the departures a previous run could not finish.
    pub(super) fn resume_departures(&mut self, store: &Persistence) {
        let records = store.list_group_departures().unwrap_or_else(|error| {
            let message = format!("held leave notices unreadable: {error}");
            dlog::write(LogLevel::Warn, kinds::REHYDRATE, "", &message);
            Vec::new()
        });
        for (group_id, json) in records {
            // A group that is open again owns its room; so does nothing at
            // all when the record cannot be read.
            let record = serde_json::from_slice::<DepartureRecord>(&json).ok();
            let Some(record) = record.filter(|_| !self.groups.holds(&group_id)) else {
                self.drop_departure_record(&group_id);
                continue;
            };
            let room = self.open_group_room(
                &record.mesh_id,
                &record.group_id,
                record.listen_port,
                record.static_peer.clone(),
            );
            // Without its room the notice waits in the store for the next run.
            if let Ok(node) = room {
                self.departures.push(Departure {
                    record,
                    node,
                    retry: PublishRetry::default(),
                });
            }
        }
    }

    fn end_departure(&self, departure: &Departure) {
        let group_id = &departure.record.group_id;
        runtime::close_room(
            &self.shared_node,
            &departure.node,
            &departure.record.mesh_id,
            &group_channels(group_id),
            &format!("{KIND} {group_id}"),
        );
        self.drop_departure_record(group_id);
    }

    fn drop_departure_record(&self, group_id: &str) {
        let Some(store) = self.groups.persistence() else {
            return;
        };
        if let Err(error) = store.delete_group_departure(group_id) {
            let message = format!("failed to delete held leave notice: {error}");
            dlog::write(LogLevel::Warn, kinds::PERSIST, group_id, &message);
        }
    }
}
