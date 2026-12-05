//! The name a group's room goes by on Moss, and the secret it comes from
//! (ADR 0059).
//!
//! An invitation names the group, never its room on Moss: anyone holding
//! one could otherwise join that room before the admin admits them and see
//! every member's node. The creator mints a secret; the room is named after
//! its hash. An admin hands it to a joiner sealed with a key exported from
//! the MLS epoch the Welcome puts the joiner in, so only a member of that
//! epoch can open it, and only to a joiner the group stays on Moss with.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::mls_crypto::MlsSessionCrypto;

const ROOM_DOMAIN: &[u8] = b"mosh-group-room-v1";
const SEAL_LABEL: &str = "mosh-group-room-seal-v1";
const NONCE_LEN: usize = 12;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct RoomSecret(String);

impl std::fmt::Debug for RoomSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RoomSecret(..)")
    }
}

impl RoomSecret {
    pub(super) fn mint() -> Self {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Self(hex::encode(bytes))
    }

    /// The room's name on Moss.
    pub(super) fn moss_room(&self) -> String {
        let digest = Sha256::new()
            .chain_update(ROOM_DOMAIN)
            .chain_update(self.0.as_bytes())
            .finalize();
        format!("grouproom-{}", hex::encode(&digest[..16]))
    }

    /// The secret sealed for whoever is a member at `crypto`'s epoch.
    pub(super) fn seal(&self, crypto: &MlsSessionCrypto, group_id: &str) -> Option<String> {
        let cipher = cipher(crypto, group_id)?;
        let mut nonce = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), self.0.as_bytes())
            .ok()?;
        Some(crate::conversation::encode(&[&nonce[..], &sealed].concat()))
    }

    /// Opens a secret sealed for `crypto`'s epoch; None if it was not.
    pub(super) fn open(sealed: &str, crypto: &MlsSessionCrypto, group_id: &str) -> Option<Self> {
        let bytes = crate::conversation::decode(sealed).ok()?;
        if bytes.len() <= NONCE_LEN {
            return None;
        }
        let (nonce, sealed) = bytes.split_at(NONCE_LEN);
        let plain = cipher(crypto, group_id)?
            .decrypt(Nonce::from_slice(nonce), sealed)
            .ok()?;
        String::from_utf8(plain).ok().map(Self)
    }
}

fn cipher(crypto: &MlsSessionCrypto, group_id: &str) -> Option<Aes256Gcm> {
    let key = crypto.metadata_key(SEAL_LABEL, group_id.as_bytes()).ok()?;
    Aes256Gcm::new_from_slice(&key).ok()
}
