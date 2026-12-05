//! The counterpart's KeyPackage, Welcome and Hello once they are routed here.

use super::*;

impl PrivateDmSession {
    pub(super) fn accept_legacy_key_package(
        &mut self,
        name: &str,
        account: Option<AccountId>,
        onion: Option<OnionAddress>,
        key_package: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        if self.expected_invitee()?.is_some() {
            return Err(PrivateDmRuntimeError::InvalidInvite(
                "targeted DM requires authenticated admission".into(),
            ));
        }
        self.admit_invitation_package(name, account, onion, key_package)
    }

    pub(super) fn accept_welcome(
        &mut self,
        welcome_b64: &str,
        ratchet_tree_b64: &str,
        _from_device: &str,
        account: Option<AccountId>,
        (onion, room): (Option<OnionAddress>, Option<&str>),
    ) -> Result<(), PrivateDmRuntimeError> {
        // A linked client accepts only its authorized private admission.
        if self
            .membership
            .as_ref()
            .is_some_and(|membership| membership.is_joining())
        {
            return Ok(());
        }
        if self.peer_joined {
            return Ok(());
        }
        let owner = self
            .invite_uri
            .as_deref()
            .map(|raw| {
                let invite = ParsedInvite::parse(raw)?;
                invite_ownership::verify_invite_owner(raw, &invite)
                    .map_err(PrivateDmRuntimeError::InvalidInvite)
            })
            .transpose()?
            .flatten();
        let name = self.crypto.join_welcome_pinned(
            &decode(welcome_b64)?,
            &decode(ratchet_tree_b64)?,
            &self.fingerprint,
            owner.as_ref().map(|owner| owner.mls_signer.as_slice()),
            None,
        )?;
        self.note_peer_name(&name);
        self.note_peer_account(owner.map(|owner| owner.account).or(account));
        self.pin_peer_onion(onion);
        self.take_room(room);
        self.note_handshake_frame();
        // Joined: stop retransmitting the KeyPackage.
        self.pending_key_package = None;
        Ok(())
    }

    pub(super) fn accept_hello(
        &mut self,
        hello_ciphertext_b64: &str,
        from_device: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        // Decrypting authenticates: only the MLS peer can produce a
        // ciphertext this group accepts.
        // The MLS error names the cause (a replay of an already read
        // message, a stale epoch, a forgery); it carries no key
        // material.
        let (plaintext, from_device) =
            match self.decrypt_contact_control(&decode(hello_ciphertext_b64)?, from_device) {
                Ok(Some(result)) => result,
                Ok(None) => return Ok(()),
                Err(error) => {
                    dlog::write(
                        LogLevel::Warn,
                        kinds::HANDSHAKE,
                        &self.session_id,
                        &format!("dropping unverifiable hello: {error}"),
                    );
                    return Ok(());
                }
            };
        if let Ok(account) = String::from_utf8(plaintext) {
            self.note_peer_account(Some(AccountId::new(account)));
        }
        self.note_authenticated_frame(&from_device);
        // The sender needs our proof too; the tick answers
        // (`pump_hello`).
        self.hello_answer_due = true;
        Ok(())
    }
}
