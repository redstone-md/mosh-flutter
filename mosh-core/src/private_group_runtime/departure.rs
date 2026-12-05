//! A leave the members who stay have not confirmed. The group is gone from
//! this device, but its notice keeps going out in the group's room until a
//! member of that time answers that its tree has dropped the leaf, or the
//! notice is `LIFETIME_MS` old. A peer taking the frame proves nothing: only
//! one member commits a removal (`leave`), and that member may be away.

use super::publish_retry::PublishRetry;
use super::*;
use crate::sender_auth::SenderProof;

pub(super) mod leave;
mod room;

#[cfg(test)]
#[path = "departure_tests.rs"]
mod tests;

/// How long a leave nobody confirms keeps its room. A group nobody returns to
/// in that time is taken to be abandoned.
const LIFETIME_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Serialize, Deserialize)]
struct DepartureRecord {
    group_id: String,
    mesh_id: String,
    listen_port: u16,
    static_peer: Option<String>,
    org_pubkey: Option<String>,
    /// The leaf that left, by signature key (hex). A stored group of this
    /// signer is the leave itself, cut short; of any other, a rejoin.
    signer: String,
    /// Who may confirm the removal: the leaves that stayed, the same way.
    members: Vec<String>,
    left_at_ms: u64,
    /// Control frames to hand over, as they go on the wire.
    notices: Vec<Vec<u8>>,
}

impl DepartureRecord {
    /// The record's row. A group left more than once holds one per leaf.
    fn key(&self) -> String {
        format!("{}/{}", self.group_id, self.signer)
    }

    fn expired(&self, now: u64) -> bool {
        now.saturating_sub(self.left_at_ms) >= LIFETIME_MS
    }
}

pub(crate) struct Departure {
    record: DepartureRecord,
    room: super::session::GroupRoom,
    retry: PublishRetry,
}

impl Departure {
    /// The leave of `session`, when it owes the members it leaves anything.
    pub(super) fn of(session: &mut GroupSession) -> Result<Option<Self>, PrivateGroupError> {
        let Some(leave) = session.leave()? else {
            return Ok(None);
        };
        let stored = session.to_persisted_record();
        Ok(Some(Self {
            record: DepartureRecord {
                group_id: stored.group_id,
                mesh_id: stored.mesh_id,
                listen_port: stored.listen_port,
                static_peer: stored.static_peer,
                org_pubkey: stored.org_pubkey,
                signer: leave.signer,
                members: leave.members,
                left_at_ms: now_ms(),
                notices: leave.notices,
            },
            room: session.room(),
            retry: PublishRetry::default(),
        }))
    }

    fn control_channel(&self) -> String {
        format!("{CONTROL_CHANNEL_PREFIX}{}", self.record.group_id)
    }

    /// Send the notices. False while the room has nobody to take them.
    fn publish(&self) -> Result<bool, PrivateGroupError> {
        let channel = self.control_channel();
        for notice in &self.record.notices {
            match self
                .room
                .rooms
                .publish(&self.record.mesh_id, &channel, notice)
            {
                Ok(()) => {}
                Err(PublishError::NoPeers(_)) => return Ok(false),
                Err(PublishError::Other(error)) => return Err(PrivateGroupError::Moss(error)),
            }
        }
        Ok(true)
    }

    /// One paced attempt.
    fn retry(&mut self) {
        if !self.retry.due() {
            return;
        }
        let peers = PublishRetry::peers();
        let result = self.publish();
        self.retry.attempted(!matches!(result, Ok(false)), peers);
        if let Err(error) = result {
            dlog::write_repeating(
                LogLevel::Warn,
                kinds::FRAME,
                &self.record.group_id,
                &format!("leave notice deferred: {error}"),
            );
        }
    }

    /// Whether `payload`, a control frame of the room, is the word of a
    /// member of that time that the leaf is gone. With the group's state
    /// erased, that membership is all this device can still check.
    fn confirmed_by(&self, payload: &[u8]) -> bool {
        let unwrapped = serde_json::from_slice::<OrgSigned>(payload).map(|org| org.payload);
        let proof = unwrapped.as_deref().unwrap_or(payload);
        let Ok(proof) = serde_json::from_slice::<SenderProof>(proof) else {
            return false;
        };
        let channel = self.control_channel();
        let context = OrgContext {
            org_pubkey: self.record.org_pubkey.as_deref().unwrap_or(""),
            mesh_id: &self.record.mesh_id,
            channel_kind: &channel,
        };
        let Ok(sender) = proof.verify(&context) else {
            return false;
        };
        let answer = serde_json::from_slice::<ControlEnvelope>(&sender.payload);
        self.record
            .members
            .contains(&hex::encode(&sender.mls_signer))
            && matches!(answer, Ok(ControlEnvelope::Departed { group_id, signer })
                if group_id == self.record.group_id && signer == self.record.signer)
    }
}

impl PrivateGroupRuntime {
    /// Keep `departure` in place of its group, which leaves this device now.
    /// The group's room passes to the departure.
    pub(super) fn hold_departure(
        &mut self,
        mut departure: Departure,
    ) -> Result<(), PrivateGroupError> {
        if let Some(store) = self.groups.persistence() {
            let json = serde_json::to_vec(&departure.record)
                .map_err(|error| PrivateGroupError::Codec(error.to_string()))?;
            store.put_group_departure(&departure.record.key(), &json)?;
        }
        self.forget_local_group(&departure.record.group_id);
        departure.retry();
        self.departures.push(departure);
        Ok(())
    }

    /// Send the held notices again, and drop those nobody answered in time.
    pub(super) fn pump_departures(&mut self) {
        self.departures.iter_mut().for_each(Departure::retry);
        let now = now_ms();
        self.end_departures(|held| held.record.expired(now));
    }

    /// End the held leaves that `message` confirms.
    pub(super) fn hear_departure_answer(&mut self, message: &MossReceivedMessage) {
        self.end_departures(|held| {
            held.control_channel() == message.channel && held.confirmed_by(&message.payload)
        });
    }

    /// Pick up the leaves a previous run left unconfirmed.
    pub(super) fn resume_departures(&mut self, store: &Persistence) {
        let records = store.list_group_departures().unwrap_or_else(|error| {
            let message = format!("held leave notices unreadable: {error}");
            dlog::write(LogLevel::Warn, kinds::REHYDRATE, "", &message);
            Vec::new()
        });
        let stored = self.groups.stored_records::<PersistedGroupSession>();
        let now = now_ms();
        for (key, json) in records {
            let Ok(record) = serde_json::from_slice::<DepartureRecord>(&json) else {
                let message = "held leave notice unreadable, dropped";
                dlog::write(LogLevel::Warn, kinds::REHYDRATE, &key, message);
                self.drop_departure_record(&key);
                continue;
            };
            let mut stored = stored.iter();
            let cut_short = stored.any(|group| {
                group.group_id == record.group_id
                    && hex::encode(&group.signer_public) == record.signer
            });
            if cut_short {
                self.discard_local_group(&record.group_id);
            }
            if record.expired(now) {
                self.drop_departure_record(&key);
                continue;
            }
            let room = self.open_group_room(
                &record.mesh_id,
                &record.group_id,
                record.listen_port,
                record.static_peer.clone(),
            );
            // Without its room the notice waits in the store for the next run.
            if let Ok(room) = room {
                self.departures.push(Departure {
                    record,
                    room,
                    retry: PublishRetry::default(),
                });
            }
        }
    }

    fn end_departures(&mut self, over: impl Fn(&Departure) -> bool) {
        let (ended, held) = std::mem::take(&mut self.departures)
            .into_iter()
            .partition::<Vec<_>, _>(|held| over(held));
        self.departures = held;
        // Leaves of one group share its room: it closes once, with the last.
        let mut closed = Vec::new();
        for departure in ended {
            let record = &departure.record;
            self.drop_departure_record(&record.key());
            if !closed.contains(&record.group_id) {
                self.close_group_room(&record.group_id, &record.mesh_id);
                closed.push(record.group_id.clone());
            }
        }
    }

    fn drop_departure_record(&self, key: &str) {
        let Some(store) = self.groups.persistence() else {
            return;
        };
        if let Err(error) = store.delete_group_departure(key) {
            let message = format!("failed to delete held leave notice: {error}");
            dlog::write(LogLevel::Warn, kinds::PERSIST, key, &message);
        }
    }
}
