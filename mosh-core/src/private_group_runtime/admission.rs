//! A joiner's KeyPackage at the admin and the Welcome that answers it.

use super::*;

impl GroupSession {
    /// The joiner's route claim comes with its KeyPackage, so an admin that
    /// reaches it only over Tor can answer.
    pub(super) fn accept_key_package(
        &mut self,
        participant_id: String,
        key_package_b64: &str,
        joiner_binding: Option<&crate::sender_auth::SenderProof>,
        joiner_route: Option<&crate::sender_auth::SenderProof>,
        sender: Option<&AccountId>,
        own_fp: String,
    ) -> Result<(), PrivateGroupError> {
        if !self.acting_admin() {
            return Ok(());
        }
        self.accept_routes(joiner_route.map(std::slice::from_ref).unwrap_or_default());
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

    pub(super) fn accept_welcome(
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
}
