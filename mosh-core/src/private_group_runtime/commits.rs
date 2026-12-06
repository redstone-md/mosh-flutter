//! MLS commits, sequencing, and resync.

use super::*;

impl GroupSession {
    pub(super) fn handle_moss_message(
        &mut self,
        message: MossReceivedMessage,
    ) -> Result<(), PrivateGroupError> {
        // Control frames are exempt from the replay set, the same rule the
        // DM runtime pins for its own control channel: every branch of
        // `handle_control` is idempotent (the sequencer dedups applied
        // commits, a KeyPackage dedups by signer-is-member, a Welcome is
        // `!joined`-guarded, manifests and offers dedup by id), and
        // re-delivery is the recovery mechanism. Recording a control frame
        // BEFORE processing it would blackhole the bytes of anything that
        // failed — a retransmission could never repair the session because
        // the hash of the failed frame was already filed as seen.
        //
        // Blob frames are exempt too, as in the DM runtime. Chunk frames are
        // deterministic, so a chunk served again (a retried preview, or for a
        // member who watched another member's download pass and now asks for
        // the file itself) is byte-identical to the first; so is a repeated
        // request for a chunk that got lost. Both sides are idempotent:
        // serving re-reads the file, and ingest skips a chunk it already
        // holds or never asked for.
        if message.channel == self.data_channel {
            if self.seen.contains(&message.channel, &message.payload) {
                return Ok(());
            }
            self.handle_data(message.payload.clone())?;
            self.seen.seen_before(&message.channel, &message.payload);
            return Ok(());
        }
        if message.channel == self.control_channel {
            let incoming = self.unwrap_control(message.payload)?;
            let previous_epoch = self.crypto.epoch();
            self.incoming_org_control = incoming.original_org;
            let result = self.handle_control(incoming.payload, incoming.sender_account);
            self.incoming_org_control = None;
            if self.crypto.epoch() != previous_epoch {
                self.history_dispatch.invalidate();
            }
            // Control frames are the only ones that move the MLS tree, by any
            // route: a commit, a resync replay, a Welcome, or a departure we
            // committed ourselves. Derive the admin once, here, rather than at
            // each of them — and on the error path too, since a frame that
            // failed late may still have changed membership.
            self.reconcile_admin();
            result
        } else if message.channel == self.blob_channel {
            self.handle_blob(message.payload)
        } else {
            Ok(())
        }
    }

    /// Merge a control-channel commit in epoch order. Duplicates and stale
    /// replays are no-ops; future commits are buffered and drained once their
    /// epoch is reached; an unreachable buffered commit triggers a resync
    /// request (spec §7). Org groups also check a stale commit as a fork and
    /// witness a merge at our epoch, so a rival for it can be proven later.
    pub(super) fn apply_commit_sequenced(
        &mut self,
        commit_b64: String,
    ) -> Result<(), PrivateGroupError> {
        self.note_org_fork(&commit_b64);
        let probe = self.merge_probe(&commit_b64);
        let retired = self.retired_record();
        let mut sequencing = Sequencing::new(self.persistence.as_deref(), &self.group_id)
            .retiring(retired.as_deref());
        let outcome = sequence_commit(
            &mut self.crypto,
            &mut self.sequencer,
            &mut sequencing,
            &commit_b64,
        );
        let departed = sequencing.departed;
        self.retire_room_secret(departed);
        let outcome = outcome?;
        if let Some((epoch, before)) = probe {
            if self.crypto.epoch() > Some(epoch) {
                self.witness_merge(epoch, before, &decode(&commit_b64)?);
            }
        }
        match outcome {
            SequenceOutcome::Done => {
                // A real commit closed the gap: clear any stale rejoin hint so
                // a transient/forged gap can never wedge the flag permanently.
                self.needs_rejoin = false;
                Ok(())
            }
            SequenceOutcome::Gapped => self.request_resync_if_gapped(),
        }
    }

    pub(super) fn request_resync_if_gapped(&mut self) -> Result<(), PrivateGroupError> {
        let Some(current) = self.crypto.epoch() else {
            return Ok(());
        };
        if !self.sequencer.gap(current) || !self.sequencer.should_request(current) {
            return Ok(());
        }
        let request = ControlEnvelope::ResyncRequest {
            group_id: self.group_id.clone(),
            from_fingerprint: self.crypto.fingerprint(),
            have_epoch: current,
        };
        // Undo the request reservation if publishing failed, so the next gap
        // sighting retries instead of going silent until restart.
        let result = self.publish_control(&request);
        if result.is_err() {
            self.sequencer.rearm();
        }
        result
    }

    /// Admin-only: reply to a member's ResyncRequest with logged commits >=
    /// have_epoch. A DB read error skips the reply rather than sending an
    /// empty one (which the requester would read as "unbridgeable → rejoin").
    pub(super) fn serve_resync_request(
        &self,
        for_fingerprint: String,
        have_epoch: u64,
    ) -> Result<(), PrivateGroupError> {
        let Some(p) = self.persistence.as_ref() else {
            return Ok(());
        };
        let rows = match p.list_group_commits_from(&self.group_id, have_epoch) {
            Ok(rows) => rows,
            Err(e) => {
                dlog::write(
                    LogLevel::Warn,
                    kinds::RESYNC,
                    &self.group_id,
                    &format!("resync read failed: {e}"),
                );
                return Ok(());
            }
        };
        let commits = rows
            .into_iter()
            .map(|(epoch, bytes)| ResyncCommit {
                epoch,
                commit_b64: encode(&bytes),
            })
            .collect();
        let response = ControlEnvelope::ResyncResponse {
            group_id: self.group_id.clone(),
            for_fingerprint,
            commits,
        };
        self.publish_control(&response)
    }

    /// Requester side: feed an admin's replay through sequencing. If a gap
    /// remains, try one more request from the advanced epoch before declaring
    /// rejoin; otherwise clear any stale rejoin hint.
    pub(super) fn absorb_resync_response(
        &mut self,
        commits: Vec<ResyncCommit>,
    ) -> Result<(), PrivateGroupError> {
        for commit in &commits {
            self.note_org_fork(&commit.commit_b64);
        }
        let retired = self.retired_record();
        let mut sequencing = Sequencing::new(self.persistence.as_deref(), &self.group_id)
            .retiring(retired.as_deref());
        let still_gapped = absorb_resync_commits(
            &mut self.crypto,
            &mut self.sequencer,
            &mut sequencing,
            commits,
        );
        let departed = sequencing.departed;
        self.retire_room_secret(departed);
        if !still_gapped {
            self.needs_rejoin = false;
            return Ok(());
        }
        self.sequencer.rearm();
        self.request_resync_if_gapped()?;
        if self
            .crypto
            .epoch()
            .is_some_and(|current| self.sequencer.gap(current))
        {
            self.needs_rejoin = true;
        }
        Ok(())
    }

    pub(super) fn log_commit(&self, epoch: u64, commit_bytes: &[u8]) {
        log_group_commit(
            self.persistence.as_deref(),
            &self.group_id,
            epoch,
            commit_bytes,
        );
    }
}

impl GroupSession {
    pub(super) fn accept_admission_commit(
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

    pub(super) fn accept_commit(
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

    pub(super) fn accept_resync_request(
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

    pub(super) fn accept_resync_response(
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
