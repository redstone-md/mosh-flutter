//! Authenticated read receipts and peer address hints.

use super::*;

impl PrivateDmSession {
    pub(super) fn accept_read_receipt(
        &mut self,
        receipt_ciphertext_b64: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        // Decrypting authenticates: only the MLS peer can produce a
        // ciphertext this group accepts, so a forged receipt stops
        // here and the ticks keep their color. The symmetry rule
        // lives in the runtime: when this user does not send
        // receipts, the inbound ones are dropped unread.
        let Some(true) =
            crate::read_receipts::load(&crate::api::shared_runtime::resolved_data_dir())
                .map(|setting| setting.enabled)
        else {
            return Ok(());
        };
        let Ok(ciphertext) = decode(receipt_ciphertext_b64) else {
            return Ok(());
        };
        let legacy_author = self.peer_display_name.clone().unwrap_or_default();
        let Ok(frame) = self.decrypt_contact_control(&ciphertext, &legacy_author) else {
            dlog::write(
                LogLevel::Warn,
                kinds::VERIFY,
                &self.session_id,
                "dropping unverifiable read receipt",
            );
            return Ok(());
        };
        let Some((plaintext, author)) = frame else {
            return Ok(());
        };
        let Ok(body) = decode_json::<ReadReceiptBody>(&plaintext) else {
            return Ok(());
        };
        self.note_authenticated_frame(&author);
        self.note_peer_read(&body.message_id);
        Ok(())
    }
    pub(super) fn accept_peer_announce(
        &mut self,
        _from_device: &str,
        _account: AccountId,
    ) -> Result<(), PrivateDmRuntimeError> {
        // Verified rosters own linked-client addresses; plaintext hints do not.
        if self.devices_live() {
            return Ok(());
        }
        // Plaintext only wakes the existing throttled, encrypted Hello exchange.
        // Its authenticated reply supplies the peer account.
        self.hello_answer_due = true;
        Ok(())
    }
}

impl PrivateDmSession {
    pub(super) fn accept_verified_attachment(
        &mut self,
        from_device: String,
        ciphertext: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        let context = format!("dm:{}", self.session_id);
        let (body, signer) =
            self.crypto
                .decrypt_checked(&decode(ciphertext)?, |body, signer| {
                    let manifest: AttachmentOffer =
                        serde_json::from_slice(body).map_err(|e| e.to_string())?;
                    manifest.verify(&context, Some(signer))?;
                    Ok(())
                })?;
        self.wake.devices.heard(&signer);
        let manifest: AttachmentOffer = decode_json(&body)?;
        let (author, own) = if self.devices_live() {
            self.device_author(&signer)?
        } else {
            (from_device, false)
        };
        if !own {
            self.note_authenticated_frame(&author);
        }
        self.accept_incoming_manifest(author, own, manifest)
    }

    pub(super) fn accept_delivery_ack(
        &mut self,
        ack_ciphertext_b64: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        // Decrypting authenticates: only the MLS peer can produce a
        // ciphertext this group accepts. Forged or garbled acks stop
        // here and the resend loop keeps running.
        let Ok(ciphertext) = decode(ack_ciphertext_b64) else {
            return Ok(());
        };
        let Ok((plaintext, signer)) = self.crypto.decrypt_with_signer(&ciphertext) else {
            dlog::write(
                LogLevel::Warn,
                kinds::DELIVERY,
                &self.session_id,
                "dropping unverifiable delivery ack",
            );
            return Ok(());
        };
        self.wake.devices.heard(&signer);
        let Ok(message_id) = String::from_utf8(plaintext) else {
            return Ok(());
        };
        if self.devices_live() {
            return self.accept_device_receipt(&message_id, &signer);
        }
        self.note_authenticated_frame("");
        // The peer's runtime holds the message: settle it as
        // Delivered and stop the auto-resend loop. Unknown ids (ack
        // for an attempt a restart already dropped) are ignored.
        if let Some(attempt) = self.outbound_attempts.remove(&message_id) {
            self.messages.mark_delivery(
                &message_id,
                MessageDeliveryStatus::Delivered,
                None,
                attempt.retry_count,
            )?;
            self.dirty_outbound.push(message_id.clone());
            // Session transition the field log carries: the
            // counterpart's ack settled the message as delivered.
            dlog::write(
                LogLevel::Info,
                kinds::DELIVERY,
                &self.session_id,
                &format!("message {message_id} settled delivered"),
            );
            self.resume_exhausted_sends();
        }
        Ok(())
    }

    pub(super) fn accept_typing_hint(
        &mut self,
        typing_ciphertext_b64: &str,
        from_device: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        // Decrypting authenticates: only the MLS peer can produce a
        // ciphertext this group accepts, so a forged hint stops here
        // and the session keeps quiet.
        let Ok(ciphertext) = decode(typing_ciphertext_b64) else {
            return Ok(());
        };
        let Ok(frame) = self.decrypt_contact_control(&ciphertext, from_device) else {
            dlog::write(
                LogLevel::Warn,
                kinds::VERIFY,
                &self.session_id,
                "dropping unverifiable typing hint",
            );
            return Ok(());
        };
        let Some((plaintext, author)) = frame else {
            return Ok(());
        };
        // Keep legacy body/envelope agreement; MLS determines the contact.
        if let Ok(body) = decode_json::<TypingBody>(&plaintext) {
            self.note_peer_name(&author);
            if body.device != from_device {
                return Ok(());
            }
        }
        self.note_authenticated_frame(&author);
        self.note_peer_typing(now_ms());
        Ok(())
    }
}
