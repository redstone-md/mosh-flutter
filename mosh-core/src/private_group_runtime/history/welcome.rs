//! Replaying the same join request retransmits its original accepted admission.
use super::*;
use crate::persistence::history_admission::EvidenceWrite;
use crate::sender_auth::SenderProof;
use sha2::{Digest, Sha256};

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::private_group_runtime) struct AdmissionReplay {
    welcome: Vec<u8>,
    commit: Vec<u8>,
    /// The Moss room whose secret `welcome` carries, if it carries one.
    #[serde(default)]
    sealed_room: Option<String>,
    /// The same Welcome without the secret, sent once it is retired.
    #[serde(default)]
    bare_welcome: Option<Vec<u8>>,
    #[serde(skip)]
    last_replay: Option<std::time::Instant>,
}

impl AdmissionReplay {
    pub(super) fn original_commit(&self) -> &[u8] {
        &self.commit
    }

    /// The Welcome to send while the admin sits in `room`: one that carries
    /// a secret for any other room goes without it, as that secret may be
    /// known to a member removed since it was sealed.
    fn welcome_for(&self, room: Option<String>) -> &[u8] {
        match &self.bare_welcome {
            Some(bare) if self.sealed_room != room => bare,
            _ => &self.welcome,
        }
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
        let welcome = |room| ControlEnvelope::Welcome {
            group_id: self.group_id.clone(),
            for_participant_id: participant.clone(),
            from_fingerprint: author.clone(),
            welcome_b64: encode(&outcome.welcome_bytes),
            tree_b64: encode(&outcome.tree_bytes),
            commit_b64: encode(&outcome.commit_bytes),
            admission_binding: Some(binding.clone()),
            member_routes: self.known_routes(),
            room,
        };
        let payload = |value: &ControlEnvelope| {
            super::super::wires::control_payload(
                &self.control_channel,
                &self.mesh_id,
                org_context(self.org_pubkey.as_deref(), self.org_signer.as_ref()),
                value,
            )
        };
        let sealed = room.is_some();
        Ok(AdmissionReplay {
            bare_welcome: sealed.then(|| payload(&welcome(None))).transpose()?,
            sealed_room: self.moss_room().filter(|_| sealed),
            welcome: payload(&welcome(room))?,
            commit: payload(&commit)?,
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
        let welcome = saved.welcome_for(self.moss_room());
        match joiner {
            Some(joiner) => self.send_to_member(joiner, &self.control_channel, welcome)?,
            None => self.publish_best_effort(&self.control_channel, welcome)?,
        }
        self.publish_best_effort(&self.control_channel, &saved.commit)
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
