//! A room secret for a chat that connected without one (ADR 0058).
//!
//! A chat from a build before trusted rooms has no secret, so it meets in
//! the room its invitation names. Once connected, the member with the lowest
//! MLS signer key draws a secret and offers it over the chat itself, MLS
//! encrypted, with each Hello. The offerer keeps speaking in the invited room
//! and already hears the secret one; a member that takes the offer moves at
//! once and confirms, and the confirmation moves the offerer. Offers that
//! cross converge: a confirmed secret beats an offered one, and between two
//! of the same kind the lower wins, so every member ends in one room.

use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct RoomOffer {
    secret: String,
    /// The sender meets in this room already, rather than offering it.
    confirmed: bool,
}

impl RoomOffer {
    /// Orders offers: a confirmed secret first, then the lower secret.
    fn rank(confirmed: bool, secret: [u8; 32]) -> (bool, [u8; 32]) {
        (!confirmed, secret)
    }
}

impl PrivateDmSession {
    /// Draws the secret when this device is the chat's drawer, then offers
    /// it with every Hello until a member confirms it.
    pub(super) fn pump_room_offer(&mut self) {
        if self.state != DmSessionState::Connected || !self.can_encrypt_for_peer() {
            return;
        }
        if self.route.room.is_none() && self.draws_room() {
            let mut secret = [0u8; 32];
            rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut secret);
            self.route.room = Some(secret);
            self.route.offered = true;
            self.record_dirty = true;
            self.describe_counterpart();
        }
        if self.route.offered && self.route.offer_hello_ms != self.last_hello_send_ms {
            self.route.offer_hello_ms = self.last_hello_send_ms;
            self.send_room_offer(false);
        }
    }

    /// Takes a member's offer when it outranks this device's room, and
    /// answers one this device's room outranks.
    pub(super) fn receive_room_offer(
        &mut self,
        ciphertext: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        let (body, signer) = self.crypto.decrypt_with_signer(&decode(ciphertext)?)?;
        if signer == self.crypto.signer_public() {
            return Ok(());
        }
        let offer: RoomOffer = decode_json(&body)?;
        let secret = hex::decode(&offer.secret)
            .ok()
            .and_then(|secret| <[u8; 32]>::try_from(secret).ok())
            .ok_or_else(|| PrivateDmRuntimeError::Codec("room offer secret".into()))?;
        let theirs = RoomOffer::rank(offer.confirmed, secret);
        let ours = self
            .route
            .room
            .map(|room| RoomOffer::rank(!self.route.offered, room));
        match ours {
            Some(ours) if ours < theirs => self.send_room_offer(!self.route.offered),
            Some(ours) if ours == theirs => {}
            _ => self.take_room_offer(secret, !offer.confirmed),
        }
        Ok(())
    }

    /// The member with the lowest signer key draws, so one device of the
    /// chat does rather than one per side.
    fn draws_room(&self) -> bool {
        let own = hex::encode(self.crypto.signer_public());
        self.crypto.member_signers().into_iter().min() == Some(own)
    }

    /// Moves into `secret`'s room; `confirm` answers an offerer, which
    /// moves on the answer and already hears that room.
    fn take_room_offer(&mut self, secret: [u8; 32], confirm: bool) {
        self.route.room = Some(secret);
        self.route.offered = false;
        self.route.settled = true;
        self.record_dirty = true;
        self.describe_counterpart();
        if confirm {
            self.send_room_offer(true);
        }
    }

    fn send_room_offer(&mut self, confirmed: bool) {
        let Some(room) = self.route.room else {
            return;
        };
        let offer = RoomOffer {
            secret: hex::encode(room),
            confirmed,
        };
        let Ok(ciphertext_b64) = self.crypto.encrypt_json(&offer) else {
            return;
        };
        let envelope = ControlEnvelope::RoomOffer {
            session_id: self.session_id.clone(),
            participant_id: self.participant_id.clone(),
            ciphertext_b64,
        };
        if let Ok(payload) = serde_json::to_vec(&envelope) {
            let _ = self.route_send(ChannelKind::Control, &payload);
        }
    }
}

#[cfg(test)]
#[path = "room_offer_tests.rs"]
mod tests;
