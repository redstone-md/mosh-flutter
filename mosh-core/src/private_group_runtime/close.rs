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
    /// members who stay is held and retried when nobody could be handed it.
    pub fn close(&mut self, group_id: &str) -> Result<GroupLeaveResult, PrivateGroupError> {
        let mut departure = Departure::of(self.group_mut(group_id)?)?;
        if departure.publish()? {
            self.discard_local_group(group_id);
        } else {
            self.hold_departure(departure)?;
        }
        Ok(GroupLeaveResult {
            group_id: group_id.to_string(),
            closed: true,
        })
    }

    /// Roll back a newly opened local group without a fallible departure publish.
    pub(crate) fn discard_local_group(&mut self, group_id: &str) {
        if let Some(session) = self.forget_local_group(group_id) {
            runtime::close_room(
                &self.shared_node,
                &session.node,
                &session.mesh_id,
                &group_channels(group_id),
                &format!("{KIND} {group_id}"),
            );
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
