//! The control channel handlers.

use super::*;

#[cfg(test)]
#[path = "manifest_author_tests.rs"]
mod manifest_author_tests;

impl GroupSession {
    pub(super) fn handle_control(
        &mut self,
        payload: Vec<u8>,
        sender_account: Option<AccountId>,
    ) -> Result<(), PrivateGroupError> {
        if let Ok(proof) = serde_json::from_slice::<crate::sender_auth::SenderProof>(&payload) {
            return self.handle_authenticated_control(proof);
        }
        let envelope: ControlEnvelope = decode_json(&payload)?;
        // Admission stays compatible with existing MLS trees. Application
        // traffic without a sender proof is never admitted, even after Welcome.
        if envelope.is_application() {
            return Ok(());
        }
        if envelope.group_id() != self.group_id {
            return Ok(());
        }
        self.retain_transition_authority(&envelope)?;
        let own_fp = self.crypto.fingerprint();
        self.handle_admission_control(envelope, sender_account.as_ref(), own_fp)
    }

    fn handle_admission_control(
        &mut self,
        envelope: ControlEnvelope,
        sender: Option<&AccountId>,
        own_fp: String,
    ) -> Result<(), PrivateGroupError> {
        match envelope {
            ControlEnvelope::KeyPackage {
                participant_id,
                key_package_b64,
                joiner_binding,
                member_route,
                ..
            } if self.participant_id != participant_id => {
                if self.acting_admin() {
                    self.accept_routes(member_route.as_slice());
                }
                self.accept_key_package(
                    participant_id,
                    &key_package_b64,
                    joiner_binding.as_ref(),
                    sender,
                    own_fp,
                )
            }
            ControlEnvelope::Welcome {
                ref for_participant_id,
                ..
            } if !self.joined && !self.is_admin && self.participant_id == *for_participant_id => {
                self.join_by_welcome(envelope, sender)
            }
            ControlEnvelope::Welcome {
                from_fingerprint,
                commit_b64,
                admission_binding,
                ..
            } if self.joined && !self.is_admin => {
                if let Some(binding) = &admission_binding {
                    self.retain_admission_association(&commit_b64, binding)?;
                }
                self.accept_admission_commit(&from_fingerprint, commit_b64, sender)
            }
            other => self.handle_membership_control(other, sender, own_fp),
        }
    }

    /// This member's own Welcome: it joins, learns the members' routes and
    /// takes the room the admin named.
    fn join_by_welcome(
        &mut self,
        envelope: ControlEnvelope,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        let ControlEnvelope::Welcome {
            from_fingerprint,
            welcome_b64,
            tree_b64,
            commit_b64,
            admission_binding,
            member_routes,
            room,
            ..
        } = envelope
        else {
            return Ok(());
        };
        self.accept_routes(&member_routes);
        self.accept_welcome(
            &from_fingerprint,
            &welcome_b64,
            &tree_b64,
            commit_b64,
            admission_binding.as_ref(),
            sender,
        )?;
        self.take_room(room.as_deref());
        Ok(())
    }

    fn handle_membership_control(
        &mut self,
        envelope: ControlEnvelope,
        sender: Option<&AccountId>,
        own_fp: String,
    ) -> Result<(), PrivateGroupError> {
        match envelope {
            ControlEnvelope::Commit {
                commit_b64,
                roster_version,
                admission_binding,
                ..
            } if self.joined => {
                if let Some(binding) = &admission_binding {
                    self.retain_admission_association(&commit_b64, binding)?;
                }
                self.accept_commit(commit_b64, roster_version, sender)
            }
            ControlEnvelope::SelfRemove {
                from_fingerprint,
                proposal_b64,
                leave_statement_b64,
                name_state_proof_b64,
                ..
            } if from_fingerprint != own_fp => self.accept_departure(
                &proposal_b64,
                leave_statement_b64.as_deref(),
                name_state_proof_b64,
            ),
            ControlEnvelope::ResyncRequest {
                from_fingerprint,
                have_epoch,
                ..
            } if from_fingerprint != own_fp => {
                self.accept_resync_request(from_fingerprint, have_epoch, sender)
            }
            ControlEnvelope::ResyncResponse {
                for_fingerprint,
                commits,
                ..
            } if self.joined && for_fingerprint == own_fp => {
                self.accept_resync_response(commits, sender)
            }
            ControlEnvelope::MemberRoutes { routes, room, .. } if self.joined => {
                self.accept_routes(&routes);
                self.adopt_room(room.as_deref());
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
