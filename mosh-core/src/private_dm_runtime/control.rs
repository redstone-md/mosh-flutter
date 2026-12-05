//! The control channel: handshake, receipts, and call signaling envelopes.

use super::*;

mod feedback;
mod handshake;

#[cfg(test)]
#[path = "welcome_auth_tests.rs"]
mod welcome_auth_tests;

impl PrivateDmSession {
    pub(super) fn handle_control(&mut self, payload: Vec<u8>) -> Result<(), PrivateDmRuntimeError> {
        let envelope: ControlEnvelope = decode_json(&payload)?;
        let envelope = self.unwrap_invitation_admission(envelope)?;
        if let ControlEnvelope::PlusMetadata { session_id, frame } = envelope {
            return if session_id == self.session_id {
                self.receive_plus(&frame)
            } else {
                Ok(())
            };
        }
        if let ControlEnvelope::NodeAddress {
            session_id,
            participant_id,
            ciphertext_b64,
        } = envelope
        {
            return match self.is_from_counterpart(&session_id, &participant_id) {
                true => self.accept_node_address(&ciphertext_b64),
                false => Ok(()),
            };
        }
        if let ControlEnvelope::RoomOffer {
            session_id,
            participant_id,
            ciphertext_b64,
        } = envelope
        {
            return match self.is_from_counterpart(&session_id, &participant_id) {
                true => self.receive_room_offer(&ciphertext_b64),
                false => Ok(()),
            };
        }
        if let ControlEnvelope::MessageDeletion { session_id, frame } = envelope {
            return if session_id == self.session_id {
                self.receive_deletion_frame(frame)
            } else {
                Ok(())
            };
        }

        self.handle_handshake_control(envelope)
    }

    fn handle_handshake_control(
        &mut self,
        envelope: ControlEnvelope,
    ) -> Result<(), PrivateDmRuntimeError> {
        match envelope {
            ControlEnvelope::AuthenticatedKeyPackage {
                session_id,
                proof_b64,
            } if session_id == self.session_id && matches!(self.role, SessionRole::Alice) => {
                self.accept_authenticated_key_package(&proof_b64)
            }
            ControlEnvelope::KeyPackage {
                session_id,
                participant_id,
                from_device,
                key_package_b64,
                account,
                onion,
            } if self.is_alice_session(&session_id, &participant_id) => {
                self.accept_legacy_key_package(&from_device, account, onion, &key_package_b64)
            }
            ControlEnvelope::Welcome {
                session_id,
                participant_id,
                from_device,
                welcome_b64,
                ratchet_tree_b64,
                account,
                onion,
                room,
            } if self.is_bob_session(&session_id, &participant_id) => self.accept_welcome(
                &welcome_b64,
                &ratchet_tree_b64,
                &from_device,
                account,
                (onion, room.as_deref()),
            ),
            other => self.handle_presence_control(other),
        }
    }

    /// The counterpart's device claim and its Hello, once the handshake
    /// has made it a counterpart.
    fn handle_presence_control(
        &mut self,
        envelope: ControlEnvelope,
    ) -> Result<(), PrivateDmRuntimeError> {
        match envelope {
            ControlEnvelope::DeviceIdentity {
                session_id,
                participant_id,
                ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_identity_claim(&ciphertext_b64)
            }
            ControlEnvelope::Hello {
                session_id,
                participant_id,
                from_device,
                hello_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_hello(&hello_ciphertext_b64, &from_device)
            }
            other => self.handle_feedback_control(other),
        }
    }

    fn handle_feedback_control(
        &mut self,
        envelope: ControlEnvelope,
    ) -> Result<(), PrivateDmRuntimeError> {
        match envelope {
            ControlEnvelope::DeliveryAck {
                session_id,
                participant_id,
                ack_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_delivery_ack(&ack_ciphertext_b64)
            }
            ControlEnvelope::TypingIndicator {
                session_id,
                participant_id,
                from_device,
                typing_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_typing_hint(&typing_ciphertext_b64, &from_device)
            }
            ControlEnvelope::AttachmentManifest {
                session_id,
                participant_id,
                from_device,
                manifest_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_verified_attachment(from_device, &manifest_ciphertext_b64)
            }
            ControlEnvelope::ReadReceipt {
                session_id,
                participant_id,
                receipt_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_read_receipt(&receipt_ciphertext_b64)
            }
            ControlEnvelope::PeerAnnounce {
                session_id,
                participant_id,
                from_device,
                account,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_peer_announce(&from_device, account)
            }
            ControlEnvelope::WakeAddress {
                session_id,
                participant_id,
                wake_ciphertext_b64,
            } if self.is_from_counterpart(&session_id, &participant_id) => {
                self.accept_wake_address(&wake_ciphertext_b64)
            }
            other => self.handle_call_control(other),
        }
    }
}
