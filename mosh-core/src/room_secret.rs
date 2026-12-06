//! The name a room goes by on Moss, and the secret it comes from (ADR
//! 0059). Groups, orgs and trusted chats use it.
//!
//! An invitation or a bundle names the room's owner, never its room on Moss:
//! anyone holding one could otherwise join that room and see every member's
//! node. A member draws a secret and the room is named after its hash; how
//! the secret reaches the other members is the owner's business.
//!
//! A member that leaves keeps the secret. So once one goes, the secret is
//! stale: its holder keeps the room off Moss and, as soon as the room may be
//! on Moss for it again, draws a new one and hands it on to those who stay.
//! Of two secrets the one drawn later stands, so members that drew at once
//! agree.

use std::collections::BTreeSet;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Which kind of room a secret names, and so the room's prefix on Moss.
#[derive(Clone, Copy)]
pub(crate) enum RoomKind {
    Group,
    Org,
    Dm,
}

impl RoomKind {
    fn domain(self) -> &'static [u8] {
        match self {
            Self::Group => b"mosh-group-room-v1",
            Self::Org => b"mosh-org-room-v1",
            Self::Dm => b"mosh-dm-room-v1",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Group => "grouproom-",
            Self::Org => "orgroom-",
            Self::Dm => "dmroom-",
        }
    }

    /// The name on Moss of the room `secret` (hex) names.
    pub(crate) fn room_name(self, secret: &str) -> String {
        let digest = Sha256::new()
            .chain_update(self.domain())
            .chain_update(secret.as_bytes())
            .finalize();
        format!("{}{}", self.prefix(), hex::encode(&digest[..16]))
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub(crate) struct RoomSecret {
    secret: String,
    /// When the secret was drawn: a group's epoch, an org's roster version.
    since: u64,
    /// The members (group leaves or org accounts) when this member last
    /// looked, so it notices one going.
    signers: BTreeSet<String>,
    /// A member went since the secret was drawn, and still knows it.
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
        Self::known_to(secret, since, BTreeSet::new())
    }

    /// `secret`, drawn at `since`, as `members` know it: one of them going
    /// makes it stale.
    pub(crate) fn known_to(secret: String, since: u64, members: BTreeSet<String>) -> Self {
        Self {
            secret,
            since,
            signers: members,
            stale: false,
        }
    }

    /// A new secret, drawn at `since`, known to `members`.
    pub(crate) fn mint(since: u64, members: BTreeSet<String>) -> Self {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Self::known_to(hex::encode(bytes), since, members)
    }

    /// The room's name on Moss.
    pub(crate) fn moss_room(&self, kind: RoomKind) -> String {
        kind.room_name(&self.secret)
    }

    pub(crate) fn is_stale(&self) -> bool {
        self.stale
    }

    /// When the secret was drawn.
    pub(crate) fn since(&self) -> u64 {
        self.since
    }

    /// Whether this secret stands over `other`: drawn later, or, drawn at
    /// the same time, the greater one.
    pub(crate) fn newer_than(&self, other: &Self) -> bool {
        (self.since, &self.secret) > (other.since, &other.secret)
    }

    /// Looks at the members now. True when one that knew the secret left,
    /// which makes it stale.
    pub(crate) fn notice(&mut self, current: BTreeSet<String>) -> bool {
        if self.signers == current {
            return false;
        }
        let left = self.known_beyond(&current);
        self.stale |= left;
        self.signers = current;
        left
    }

    /// Whether a member that knew the secret when this holder last looked
    /// is not among `members`.
    pub(crate) fn known_beyond(&self, members: &BTreeSet<String>) -> bool {
        self.signers.iter().any(|signer| !members.contains(signer))
    }

    /// A member may have left at `version`, maybe one this holder never
    /// saw beside the secret: a secret drawn before then is stale. True
    /// when that made it stale.
    pub(crate) fn retire_before(&mut self, version: u64) -> bool {
        let retired = !self.stale && self.since < version;
        self.stale |= retired;
        retired
    }

    /// The secret as members hand it on: the secret and when it was drawn.
    pub(crate) fn shared(&self) -> Vec<u8> {
        serde_json::to_vec(&(&self.secret, self.since)).expect("a string and a number encode")
    }

    /// The secret only, as a group's Welcome carries it.
    pub(crate) fn bare(&self) -> &[u8] {
        self.secret.as_bytes()
    }

    /// Reads what [`Self::shared`] wrote, now known to `members`.
    pub(crate) fn from_shared(bytes: &[u8], members: BTreeSet<String>) -> Option<Self> {
        let (secret, since): (String, u64) = serde_json::from_slice(bytes).ok()?;
        Some(Self::known_to(secret, since, members))
    }
}

const NONCE_LEN: usize = 12;

/// Seals `plain` with a key exported from `crypto`'s current MLS epoch
/// under `label`, so only a member of that epoch opens it.
pub(crate) fn seal(
    plain: &[u8],
    crypto: &crate::mls_crypto::MlsSessionCrypto,
    label: &str,
    context: &[u8],
) -> Option<String> {
    let cipher = cipher(crypto, label, context)?;
    let mut nonce = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).ok()?;
    Some(crate::conversation::encode(&[&nonce[..], &sealed].concat()))
}

/// Opens what [`seal`] sealed for `crypto`'s epoch; None if it was not.
pub(crate) fn open(
    sealed: &str,
    crypto: &crate::mls_crypto::MlsSessionCrypto,
    label: &str,
    context: &[u8],
) -> Option<Vec<u8>> {
    let bytes = crate::conversation::decode(sealed).ok()?;
    if bytes.len() <= NONCE_LEN {
        return None;
    }
    let (nonce, sealed) = bytes.split_at(NONCE_LEN);
    cipher(crypto, label, context)?
        .decrypt(Nonce::from_slice(nonce), sealed)
        .ok()
}

fn cipher(
    crypto: &crate::mls_crypto::MlsSessionCrypto,
    label: &str,
    context: &[u8],
) -> Option<Aes256Gcm> {
    let key = crypto.metadata_key(label, context).ok()?;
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
        assert_eq!(
            again.moss_room(RoomKind::Group),
            held.moss_room(RoomKind::Group)
        );
    }
}
