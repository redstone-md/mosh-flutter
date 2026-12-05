//! The name a group's room goes by on Moss, and the secret it comes from
//! (ADR 0059).
//!
//! An invitation names the group, never its room on Moss: anyone holding
//! one could otherwise join that room before the admin admits them and see
//! every member's node. The creator mints a secret; the room is named after
//! its hash. A member hands it on sealed with a key exported from an MLS
//! epoch, so only a member of that epoch can open it, and only while the
//! group is on Moss for that member, which means it trusts everyone in it:
//! an admin to a joiner in the Welcome, and every member to the others with
//! its route claims, so a member admitted while the group was off Moss
//! learns it once the group comes back.
//!
//! A member that leaves keeps the secret. So once a leaf goes, the secret is
//! stale: its holder keeps the group off Moss, and as soon as the group is
//! on Moss for it again, draws a new one and hands it on, sealed for an
//! epoch the leaver is not in. Of two secrets the one drawn in the later
//! epoch stands, so members that drew at once agree.

use std::collections::BTreeSet;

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
#[serde(from = "Stored")]
pub(super) struct RoomSecret {
    secret: String,
    /// The epoch the secret was drawn in.
    since: u64,
    /// The leaves (signature keys, hex) in the group when this member last
    /// looked, so it notices one going.
    signers: BTreeSet<String>,
    /// A leaf went since the secret was drawn, and still knows it.
    stale: bool,
}

/// Records from before rotation keep the bare secret.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Held {
        secret: String,
        since: u64,
        #[serde(default)]
        signers: BTreeSet<String>,
        #[serde(default)]
        stale: bool,
    },
    Bare(String),
}

impl From<Stored> for RoomSecret {
    fn from(stored: Stored) -> Self {
        match stored {
            Stored::Held {
                secret,
                since,
                signers,
                stale,
            } => Self {
                secret,
                since,
                signers,
                stale,
            },
            Stored::Bare(secret) => Self::drawn(secret, 0),
        }
    }
}

impl std::fmt::Debug for RoomSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("RoomSecret(..)")
    }
}

impl RoomSecret {
    fn drawn(secret: String, since: u64) -> Self {
        Self {
            secret,
            since,
            signers: BTreeSet::new(),
            stale: false,
        }
    }

    /// A new secret, drawn in `epoch`.
    pub(super) fn mint(epoch: u64) -> Self {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Self::drawn(hex::encode(bytes), epoch)
    }

    /// The room's name on Moss.
    fn moss_room(&self) -> String {
        let digest = Sha256::new()
            .chain_update(ROOM_DOMAIN)
            .chain_update(self.secret.as_bytes())
            .finalize();
        format!("grouproom-{}", hex::encode(&digest[..16]))
    }

    /// Whether this secret stands over `other`: drawn later, or, drawn in
    /// the same epoch, the greater one.
    fn newer_than(&self, other: &Self) -> bool {
        (self.since, &self.secret) > (other.since, &other.secret)
    }

    /// The secret sealed for whoever is a member at `crypto`'s epoch, as a
    /// Welcome carries it.
    pub(super) fn seal(&self, crypto: &MlsSessionCrypto, group_id: &str) -> Option<String> {
        seal(self.secret.as_bytes(), crypto, group_id)
    }

    /// Opens a secret a Welcome sealed for `crypto`'s epoch.
    fn open(sealed: &str, crypto: &MlsSessionCrypto, group_id: &str) -> Option<Self> {
        let secret = String::from_utf8(open(sealed, crypto, group_id)?).ok()?;
        Some(Self::drawn(secret, 0))
    }

    /// The secret and the epoch it was drawn in, as members hand it on.
    fn seal_shared(&self, crypto: &MlsSessionCrypto, group_id: &str) -> Option<String> {
        let plain = serde_json::to_vec(&(&self.secret, self.since)).ok()?;
        seal(&plain, crypto, group_id)
    }

    fn open_shared(sealed: &str, crypto: &MlsSessionCrypto, group_id: &str) -> Option<Self> {
        let plain = open(sealed, crypto, group_id)?;
        let (secret, since): (String, u64) = serde_json::from_slice(&plain).ok()?;
        Some(Self::drawn(secret, since))
    }
}

impl super::GroupSession {
    /// The room's name on Moss, while this member holds a secret no former
    /// member knows.
    pub(super) fn moss_room(&self) -> Option<String> {
        self.fresh_room_secret().map(RoomSecret::moss_room)
    }

    pub(super) fn fresh_room_secret(&self) -> Option<&RoomSecret> {
        self.room_secret.as_ref().filter(|held| !held.stale)
    }

    /// Keeps the room secret a Welcome sealed for this member's first epoch.
    pub(super) fn take_room(&mut self, sealed: Option<&str>) {
        let opened =
            sealed.and_then(|sealed| RoomSecret::open(sealed, &self.crypto, &self.group_id));
        if opened.is_some() && self.joined {
            self.room_secret = opened;
            self.record_dirty = true;
        }
    }

    /// Notices a leaf that went, and draws a new secret once the group is
    /// on Moss for this member again. Each turn, before the members are
    /// described.
    pub(super) fn keep_room_secret(&mut self) {
        let on_moss = !self.rooms.tor_only(&self.mesh_id);
        let epoch = self.crypto.epoch();
        let current: BTreeSet<String> = self.crypto.member_signers().into_iter().collect();
        let Some(held) = self.room_secret.as_mut() else {
            return;
        };
        // The leaves are written with the record's next change; a leaf that
        // went is one at once.
        if held.signers != current {
            let left = held.signers.iter().any(|signer| !current.contains(signer));
            held.stale |= left;
            held.signers = current.clone();
            self.record_dirty |= left;
        }
        if let (true, true, Some(epoch)) = (held.stale, on_moss, epoch) {
            *held = RoomSecret {
                signers: current,
                ..RoomSecret::mint(epoch)
            };
            self.record_dirty = true;
            self.routes.retell_to_each();
        }
    }

    /// The secret sealed for the current epoch, to go with the route claims
    /// while the group is on Moss for this member.
    pub(super) fn share_room(&self) -> Option<String> {
        if self.rooms.tor_only(&self.mesh_id) {
            return None;
        }
        self.fresh_room_secret()?
            .seal_shared(&self.crypto, &self.group_id)
    }

    /// Takes a secret another member handed on, when it opens for this
    /// epoch and stands over the one held.
    pub(super) fn adopt_room(&mut self, sealed: Option<&str>) {
        let Some(shared) =
            sealed.and_then(|sealed| RoomSecret::open_shared(sealed, &self.crypto, &self.group_id))
        else {
            return;
        };
        if self
            .room_secret
            .as_ref()
            .is_none_or(|held| shared.newer_than(held))
        {
            self.room_secret = Some(RoomSecret {
                signers: self.crypto.member_signers().into_iter().collect(),
                ..shared
            });
            self.record_dirty = true;
        }
    }
}

fn seal(plain: &[u8], crypto: &MlsSessionCrypto, group_id: &str) -> Option<String> {
    let cipher = cipher(crypto, group_id)?;
    let mut nonce = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).ok()?;
    Some(crate::conversation::encode(&[&nonce[..], &sealed].concat()))
}

/// Opens bytes sealed for `crypto`'s epoch; None if they were not.
fn open(sealed: &str, crypto: &MlsSessionCrypto, group_id: &str) -> Option<Vec<u8>> {
    let bytes = crate::conversation::decode(sealed).ok()?;
    if bytes.len() <= NONCE_LEN {
        return None;
    }
    let (nonce, sealed) = bytes.split_at(NONCE_LEN);
    cipher(crypto, group_id)?
        .decrypt(Nonce::from_slice(nonce), sealed)
        .ok()
}

fn cipher(crypto: &MlsSessionCrypto, group_id: &str) -> Option<Aes256Gcm> {
    let key = crypto.metadata_key(SEAL_LABEL, group_id.as_bytes()).ok()?;
    Aes256Gcm::new_from_slice(&key).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A record written before rotation keeps working.
    #[test]
    fn a_stored_bare_secret_names_the_same_room() {
        let stored: RoomSecret = serde_json::from_str("\"abc\"").unwrap();
        let held = RoomSecret::drawn("abc".into(), 0);
        assert_eq!(stored, held);
        let again: RoomSecret =
            serde_json::from_slice(&serde_json::to_vec(&held).unwrap()).unwrap();
        assert_eq!(again.moss_room(), held.moss_room());
    }
}
