//! MLS self-removal and release of the group room.

use super::departure::Departure;
use super::*;

#[cfg(test)]
#[path = "org_acceptance_durability_tests.rs"]
mod org_acceptance_durability_tests;

impl PrivateGroupRuntime {
    pub(crate) fn group_signer_public(
        &mut self,
        group_id: &str,
    ) -> Result<Vec<u8>, PrivateGroupError> {
        Ok(self.group_mut(group_id)?.crypto.signer_public())
    }

    /// Leave a group. It is gone from this device at once; the notice to the
    /// members who stay is held and sent until one of them confirms it.
    pub fn close(&mut self, group_id: &str) -> Result<GroupLeaveResult, PrivateGroupError> {
        match Departure::of(self.group_mut(group_id)?)? {
            Some(departure) => self.hold_departure(departure)?,
            None => self.discard_local_group(group_id),
        }
        Ok(GroupLeaveResult {
            group_id: group_id.to_string(),
            closed: true,
        })
    }

    /// Roll back a newly opened local group without a fallible departure publish.
    pub(crate) fn discard_local_group(&mut self, group_id: &str) {
        if let Some(session) = self.forget_local_group(group_id) {
            self.close_group_room(group_id, &session.node, &session.mesh_id);
        }
    }

    /// Drop a group's session and stored rows, leaving its room open.
    pub(super) fn forget_local_group(&mut self, group_id: &str) -> Option<GroupSession> {
        let session = self.groups.remove(group_id);
        self.groups.forget(group_id);
        if let Some(p) = self.groups.persistence() {
            if let Err(error) = p.delete_group(group_id) {
                dlog::write(
                    LogLevel::Warn,
                    kinds::PERSIST,
                    group_id,
                    &format!("failed to delete persisted group: {error}"),
                );
            }
        }
        session
    }
}
