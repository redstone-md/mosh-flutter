//! Group creation and admission.

use super::*;
use crate::private_dm_runtime::RoomMember;

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

impl PrivateGroupRuntime {
    pub fn create_group(
        &mut self,
        request: CreateGroupRequest,
    ) -> Result<GroupCreated, PrivateGroupError> {
        let label = sanitize_label(request.label)?;
        let listen_port = request.listen_port;
        let static_peer = request.static_peer.clone();
        let org_signer = match request.org_pubkey.as_deref() {
            Some(_) => Some(load_org_signer(self.groups.persistence().map(Arc::as_ref))?),
            None => None,
        };
        // Org groups bind the MLS leaf to the durable moss peer-id
        // (ADR 0004); plain groups keep the display-name credential.
        let credential_identity = org_signer
            .as_ref()
            .map(|signer| AccountId::of_signer(signer).into_string())
            .unwrap_or_else(|| request.display_name.clone());
        let mut crypto = MlsSessionCrypto::new(&credential_identity)?;
        crypto.create_group()?;
        let group_id = crypto.random_token("group")?;
        let mesh_id = crypto.random_token("groupmesh")?;
        let participant_id = crypto.random_token("participant")?;
        let creator_fingerprint = crypto.fingerprint();
        let room = self.open_group_room(&mesh_id, &group_id, listen_port, static_peer.clone())?;
        let device_fingerprint = room.node.account().into_string();
        let inviter = RoomMember {
            account: room.node.account(),
            onion: self.rooms.local_onion(),
        };
        let invite_uri = naming_inviter(
            &build_invite_uri(&mesh_id, &group_id, &creator_fingerprint, &label),
            &inviter,
            room.node.account_signer(),
        );

        let record = PersistedGroupSession {
            group_id: group_id.clone(),
            mesh_id: mesh_id.clone(),
            label: label.clone(),
            names: Default::default(),
            display_name: request.display_name,
            participant_id,
            device_fingerprint,
            creator_fingerprint: creator_fingerprint.clone(),
            current_admin_fingerprint: creator_fingerprint.clone(),
            is_admin: true,
            invite_uri: Some(invite_uri.clone()),
            joined: true,
            signer_public: crypto.signer_public(),
            mls_group_id: crypto.group_id_bytes().unwrap_or_default(),
            listen_port,
            static_peer,
            org_pubkey: request.org_pubkey,
            wake: Default::default(),
            forked_off: false,
            routes: Default::default(),
            room_secret: Some(super::room_secret::RoomSecret::mint()),
        };
        let session = GroupSession::new(
            record,
            room,
            crypto,
            self.groups.persistence().cloned(),
            Arc::clone(self.groups.attachment_store()),
            org_signer,
        );

        self.persist_created_group(&session)?;
        // The room stays off Moss until its members are known.
        session.describe_members();
        self.groups.insert(group_id.clone(), session);
        self.groups.mark_record_final(&group_id);
        Ok(GroupCreated {
            group_id,
            mesh_id,
            invite_uri,
            fingerprint: creator_fingerprint,
            label,
        })
    }

    fn persist_created_group(&self, session: &GroupSession) -> Result<(), PrivateGroupError> {
        let Some(store) = self.groups.persistence() else {
            return Ok(());
        };
        if let Err(error) = session.write_extra(store) {
            self.close_group_room(&session.group_id, &session.mesh_id);
            return Err(error.into());
        }
        Ok(())
    }

    pub fn join_group(
        &mut self,
        request: JoinGroupRequest,
    ) -> Result<GroupSnapshot, PrivateGroupError> {
        self.join_group_restoring(request, None)
    }
}
