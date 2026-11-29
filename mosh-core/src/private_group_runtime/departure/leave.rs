//! A member's leave: what it sends, and how the members who stay take it.
//!
//! Everyone leaves the same way. MLS forbids committing your own removal, so
//! the leaver asks and a member who stays commits: in a plain group the
//! admin, or the successor when the admin is the one leaving
//! (`should_commit_departure`); in an org group the designated roster admin
//! (`schedule_departure`).
//!
//! The ask is proven twice. The MLS self-removal proposal only checks in the
//! epoch it was made in. The `LeaveStatement`, signed with the leaf's
//! signature key, checks for as long as that leaf is in the tree, so a notice
//! that arrives after the group moved on still removes the leaver. A rejoin
//! signs with a new key, so an old statement never touches the new leaf.

use super::*;
use crate::mls_crypto::fingerprint_from_signature_key;
use crate::sender_auth::SenderProof;

#[derive(Serialize, Deserialize)]
pub(in crate::private_group_runtime) struct LeaveStatement {
    pub(in crate::private_group_runtime) leaving_group: String,
    /// The leaver's last epoch: a tree past it without the leaf removed it.
    pub(in crate::private_group_runtime) epoch: u64,
}

/// What a session owes the members it leaves.
pub(super) struct Leave {
    /// The leaving leaf, by signature key (hex).
    pub(super) signer: String,
    /// The leaves that stay, the same way.
    pub(super) members: Vec<String>,
    /// Control frames as they go on the wire.
    pub(super) notices: Vec<Vec<u8>>,
}

/// Where the tree of a member who stays has the leaf of a stated leave.
enum Leaver {
    Member(String),
    Removed(String),
    /// Nothing to say: this tree is behind the leaver's epoch, or at it
    /// without the leaf.
    Unknown,
}

impl GroupSession {
    /// None when nobody is owed anything: before the session joined, or with
    /// no other member in the group.
    pub(super) fn leave(&mut self) -> Result<Option<Leave>, PrivateGroupError> {
        let signer = hex::encode(self.crypto.signer_public());
        let mut members = self.crypto.member_signers();
        members.retain(|member| *member != signer);
        if !self.joined || members.is_empty() {
            return Ok(None);
        }
        let notices = self.leave_notices()?;
        Ok(Some(Leave {
            signer,
            members,
            notices,
        }))
    }

    fn leave_notices(&mut self) -> Result<Vec<Vec<u8>>, PrivateGroupError> {
        self.cancel_pending_deletions()?;
        let own_fp = self.crypto.fingerprint();
        let name_state_proof_b64 = self.name_handoff_proof()?;
        let proposal_bytes = self.crypto.leave_proposal_bytes()?;
        let mut notices = vec![self.control_bytes(&ControlEnvelope::SelfRemove {
            group_id: self.group_id.clone(),
            from_fingerprint: own_fp.clone(),
            proposal_b64: encode(&proposal_bytes),
            leave_statement_b64: Some(self.leave_statement()?),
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

    fn leave_statement(&self) -> Result<String, PrivateGroupError> {
        let statement = LeaveStatement {
            leaving_group: self.group_id.clone(),
            epoch: self.crypto.epoch().ok_or(PrivateGroupError::NotReady)?,
        };
        let proof = self.sign_application(&statement, &self.control_channel)?;
        let bytes =
            serde_json::to_vec(&proof).map_err(|e| PrivateGroupError::Codec(e.to_string()))?;
        Ok(encode(&bytes))
    }

    /// Take a member's leave: commit its removal when that falls to us, or
    /// tell a leaver whose leaf is gone already that it may stop asking.
    pub(in crate::private_group_runtime) fn accept_departure(
        &mut self,
        proposal_b64: &str,
        statement_b64: Option<&str>,
        name_state_proof_b64: Option<String>,
    ) -> Result<(), PrivateGroupError> {
        if let Some(encoded) = name_state_proof_b64 {
            // A bad optional handoff must not prevent a valid MLS departure.
            let handoff = decode(&encoded)
                .map_err(PrivateGroupError::from)
                .and_then(|bytes| decode_json(&bytes))
                .and_then(|proof| self.handle_authenticated_control(proof));
            if let Err(error @ PrivateGroupError::Persistence(_)) = handoff {
                return Err(error);
            }
        }
        let leaver = match statement_b64 {
            Some(statement) => self.stated_leaver(statement)?,
            // A client before the statement: its proposal, this epoch only.
            None => Leaver::Member(self.crypto.self_removal_signer(&decode(proposal_b64)?)?),
        };
        match leaver {
            Leaver::Member(signer) => self.commit_leave(signer),
            Leaver::Removed(signer) => self.publish_control(&ControlEnvelope::Departed {
                group_id: self.group_id.clone(),
                signer,
            }),
            Leaver::Unknown => Ok(()),
        }
    }

    fn stated_leaver(&mut self, statement_b64: &str) -> Result<Leaver, PrivateGroupError> {
        let proof: SenderProof = decode_json(&decode(statement_b64)?)?;
        let sender = proof
            .verify(&self.application_context(&self.control_channel))
            .map_err(PrivateGroupError::Codec)?;
        let statement: LeaveStatement = decode_json(&sender.payload)?;
        if statement.leaving_group != self.group_id {
            return Err(PrivateGroupError::Codec("leave of another group".into()));
        }
        let signer = hex::encode(&sender.mls_signer);
        // Behind the leaver, this tree is not the one the leave was made in:
        // a removal committed on it would fork. The notice comes again.
        let own = self.crypto.epoch().filter(|_| self.joined);
        let Some(own) = own.filter(|own| *own >= statement.epoch) else {
            return Ok(Leaver::Unknown);
        };
        if self.crypto.member_signers().contains(&signer) {
            self.require_application_sender(&sender)?;
            return Ok(Leaver::Member(signer));
        }
        Ok(if own > statement.epoch {
            Leaver::Removed(signer)
        } else {
            Leaver::Unknown
        })
    }

    fn commit_leave(&mut self, signer: String) -> Result<(), PrivateGroupError> {
        if self.org_pubkey.is_some() {
            self.schedule_departure(signer);
            return Ok(());
        }
        let key = hex::decode(&signer).map_err(|e| PrivateGroupError::Codec(e.to_string()))?;
        if !self.should_commit_departure(&fingerprint_from_signature_key(&key)) {
            return Ok(());
        }
        let mut candidate = self.crypto.receive_candidate()?;
        let commit_bytes = candidate.remove_member_by_signer(&signer)?;
        self.publish_membership_change(candidate, commit_bytes)
    }
}
