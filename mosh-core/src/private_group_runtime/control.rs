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
                for_participant_id,
                from_fingerprint,
                welcome_b64,
                tree_b64,
                commit_b64,
                admission_binding,
                member_routes,
                room,
                ..
            } if !self.joined && !self.is_admin && self.participant_id == for_participant_id => {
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

    fn accept_key_package(
        &mut self,
        participant_id: String,
        key_package_b64: &str,
        joiner_binding: Option<&crate::sender_auth::SenderProof>,
        sender: Option<&AccountId>,
        own_fp: String,
    ) -> Result<(), PrivateGroupError> {
        if !self.acting_admin() {
            return Ok(());
        }
        let key_package = decode(key_package_b64)?;
        if let Some(proof) = joiner_binding {
            let verified = self.verify_joiner_binding(proof, &key_package)?;
            if self.org_pubkey.is_some() && Some(&verified.account) != sender {
                return Err(PrivateGroupError::Codec("org joiner sender differs".into()));
            }
        }
        // Drop replays / rogue duplicate admit attempts whose MLS
        // signer is already covered by the roster.
        if self.crypto.key_package_signer_is_member(&key_package)? {
            if self.org_pubkey.is_none() || sender.is_some_and(|id| self.roster_contains(id)) {
                self.replay_admission(&key_package)?;
            }
            return Ok(());
        }
        if self.org_pubkey.is_some() {
            return self.admit_org_member(sender, participant_id, &key_package, joiner_binding);
        }
        self.admit_history_member(participant_id, &key_package, joiner_binding, own_fp)
    }
    fn accept_welcome(
        &mut self,
        from_fingerprint: &str,
        welcome_b64: &str,
        tree_b64: &str,
        commit_b64: String,
        admission_binding: Option<&crate::sender_auth::SenderProof>,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        if !self.commit_author_authorized(from_fingerprint, sender) {
            return Ok(());
        }
        let staged = self.crypto.stage_pinned_admission(
            &decode(welcome_b64)?,
            &decode(tree_b64)?,
            from_fingerprint,
            None,
            self.org_pubkey.as_ref().and(sender.map(AccountId::as_str)),
        )?;
        if let Some(binding) = admission_binding {
            self.verify_admission_association(
                binding,
                &staged,
                welcome_b64,
                tree_b64,
                &commit_b64,
            )?;
        }
        self.persist_pinned_admission(
            &staged,
            welcome_b64,
            tree_b64,
            &commit_b64,
            admission_binding,
        )?;
        self.crypto = staged.next;
        self.joined = true;
        self.pending_join_package = None;
        // The verified Welcome already advanced our epoch. Its old admission
        // commit is stale; the unsigned outer hint must not poison dedup.
        Ok(())
    }
    fn accept_admission_commit(
        &mut self,
        from_fingerprint: &str,
        commit_b64: String,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        if !self.commit_author_authorized(from_fingerprint, sender) {
            return Ok(());
        }
        self.apply_commit_sequenced(commit_b64)
    }
    fn accept_commit(
        &mut self,
        commit_b64: String,
        roster_version: Option<u64>,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        if self.org_pubkey.is_some() {
            // Roster-derived authority incl. the lag buffer; own
            // commits come back around but dedup as already-applied.
            self.apply_org_commit(commit_b64, roster_version, sender)
        } else {
            // Plain groups: MLS and the epoch sequencer are the
            // authority, and the sequencer also drops the echo of our own
            // commit as stale. `from_fingerprint` is a self-claim on an
            // unauthenticated channel, so gating on it stopped no
            // attacker: it froze members whose admin pointer was stale,
            // and let anyone hide a real commit by naming its recipient
            // (ADR 0023).
            self.apply_commit_sequenced(commit_b64)
        }
    }
    fn accept_resync_request(
        &mut self,
        from_fingerprint: String,
        have_epoch: u64,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        if !self.acting_admin() {
            return Ok(());
        }
        // Org groups: never serve the commit log to a revoked or
        // unknown peer — the envelope names the requester (spec §6).
        if self.org_pubkey.is_some() {
            let member = sender.is_some_and(|sender| self.roster_contains(sender));
            if !member {
                return Ok(());
            }
        }
        self.serve_resync_request(from_fingerprint, have_epoch)
    }
    fn accept_resync_response(
        &mut self,
        commits: Vec<ResyncCommit>,
        sender: Option<&AccountId>,
    ) -> Result<(), PrivateGroupError> {
        // Org groups: only a roster admin may feed us commits.
        if self.org_pubkey.is_some() && !self.commit_author_authorized("", sender) {
            return Ok(());
        }
        self.absorb_resync_response(commits)
    }
}
