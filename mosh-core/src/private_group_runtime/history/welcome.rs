//! Replaying the same join request retransmits its original accepted admission.
use super::*;
use crate::persistence::history_admission::EvidenceWrite;
use crate::sender_auth::SenderProof;
use sha2::{Digest, Sha256};
use std::borrow::Cow;

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::private_group_runtime) struct AdmissionReplay {
    welcome: Vec<u8>,
    commit: Vec<u8>,
    /// The Moss room whose secret `welcome` carries. None for a Welcome
    /// without one, and for a record an older build stored, which may
    /// carry one all the same.
    #[serde(default)]
    sealed_room: Option<String>,
    #[serde(skip)]
    last_replay: Option<std::time::Instant>,
}

impl AdmissionReplay {
    pub(super) fn original_commit(&self) -> &[u8] {
        &self.commit
    }
}

impl GroupSession {
    pub(in crate::private_group_runtime) fn prepare_admission_replay(
        &mut self,
        outcome: &AddOutcome,
        participant: String,
        author: String,
        binding: SenderProof,
        room: Option<String>,
    ) -> Result<AdmissionReplay, PrivateGroupError> {
        let commit = ControlEnvelope::Commit {
            group_id: self.group_id.clone(),
            from_fingerprint: author.clone(),
            commit_b64: encode(&outcome.commit_bytes),
            roster_version: self.own_roster_version(),
            admission_binding: Some(binding.clone()),
        };
        let sealed_room = self.moss_room().filter(|_| room.is_some());
        let welcome = ControlEnvelope::Welcome {
            group_id: self.group_id.clone(),
            for_participant_id: participant,
            from_fingerprint: author,
            welcome_b64: encode(&outcome.welcome_bytes),
            tree_b64: encode(&outcome.tree_bytes),
            commit_b64: encode(&outcome.commit_bytes),
            admission_binding: Some(binding),
            member_routes: self.known_routes(),
            room,
        };
        Ok(AdmissionReplay {
            welcome: self.control_bytes(&welcome)?,
            commit: self.control_bytes(&commit)?,
            sealed_room,
            last_replay: None,
        })
    }

    pub(in crate::private_group_runtime) fn admission_replay_key(&self, package: &[u8]) -> String {
        format!(
            "group/{}/admission-replay/{}",
            hex::encode(Sha256::digest(self.group_id.as_bytes())),
            hex::encode(Sha256::digest(package))
        )
    }

    pub(in crate::private_group_runtime) fn retain_admission_replay(
        &mut self,
        key: String,
        replay: AdmissionReplay,
    ) {
        // A persistence-free runtime has the same retry behavior with bounded RAM.
        if !self.admission_replays.contains_key(&key) && self.admission_replays.len() >= 32 {
            self.admission_replays.pop_first();
        }
        self.admission_replays.insert(key, replay);
    }

    pub(in crate::private_group_runtime) fn replay_admission(
        &mut self,
        package: &[u8],
    ) -> Result<(), PrivateGroupError> {
        let key = self.admission_replay_key(package);
        let saved = if let Some(saved) = self.admission_replays.get(&key) {
            Some(saved.clone())
        } else if let Some(store) = &self.persistence {
            store.group_history_evidence::<AdmissionReplay>(&key)?
        } else {
            None
        };
        if let Some(mut saved) = saved {
            if saved
                .last_replay
                .is_some_and(|last| last.elapsed().as_secs() < 3)
            {
                return Ok(());
            }
            self.publish_admission_replay(&saved, package)?;
            saved.last_replay = Some(std::time::Instant::now());
            self.retain_admission_replay(key, saved);
        }
        Ok(())
    }

    /// The Welcome goes to the joiner alone, as it is not in the room yet;
    /// the commit goes to the room. A joiner whose claim is unknown is
    /// looked for in the room.
    pub(in crate::private_group_runtime) fn publish_admission_replay(
        &self,
        saved: &AdmissionReplay,
        package: &[u8],
    ) -> Result<(), PrivateGroupError> {
        let joiner = self
            .crypto
            .key_package_signer(package)
            .ok()
            .and_then(|signer| self.member_at(&signer));
        let welcome = self.replay_welcome(saved)?;
        match joiner {
            Some(joiner) => self.send_to_member(joiner, &self.control_channel, &welcome)?,
            None => self.publish_best_effort(&self.control_channel, &welcome)?,
        }
        self.publish_best_effort(&self.control_channel, &saved.commit)
    }

    /// The saved Welcome, or the same one without its room secret unless
    /// the admin still sits in the room it names: a member removed since it
    /// was sealed may know that secret. A record that names no room never
    /// resends one. The joiner learns the current secret from the members.
    fn replay_welcome<'a>(
        &self,
        saved: &'a AdmissionReplay,
    ) -> Result<Cow<'a, [u8]>, PrivateGroupError> {
        if saved.sealed_room.is_some() && saved.sealed_room == self.moss_room() {
            return Ok(Cow::Borrowed(&saved.welcome));
        }
        let inner = self.unwrap_control(saved.welcome.clone())?.payload;
        let mut welcome: ControlEnvelope = decode_json(&inner)?;
        match &mut welcome {
            ControlEnvelope::Welcome {
                room: room @ Some(_),
                ..
            } => *room = None,
            _ => return Ok(Cow::Borrowed(&saved.welcome)),
        }
        Ok(Cow::Owned(self.control_bytes(&welcome)?))
    }

    /// The room secret sealed for a joiner `candidate` admits, while the
    /// group, joiner included, stays on Moss for this admin. Anyone else
    /// is never told where the room is (ADR 0059).
    pub(super) fn room_for_joiner(&self, candidate: &MlsSessionCrypto) -> Option<String> {
        self.fresh_room_secret()?;
        self.rooms
            .note_members(&self.mesh_id, &self.members_at(candidate));
        if self.rooms.tor_only(&self.mesh_id) {
            return None;
        }
        self.seal_room_for(candidate)
    }
}

pub(super) fn replay_write(
    key: &str,
    replay: &AdmissionReplay,
) -> Result<EvidenceWrite, PrivateGroupError> {
    Ok(EvidenceWrite {
        key: key.into(),
        bytes: serde_json::to_vec(replay)
            .map_err(|error| PrivateGroupError::Codec(error.to_string()))?,
    })
}
