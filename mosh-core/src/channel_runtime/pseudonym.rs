//! Who this installation is inside one public channel (MOSH-173).
//!
//! Moss names the node that published every room frame, so a channel frame
//! signed with the account key, or naming the account id, would tell anyone
//! in the channel who holds that id where the account's node runs. Each
//! channel therefore gets a key of its own, derived from the account key and
//! the channel's name: it signs every channel frame, and a member who knows
//! the account id cannot tell it apart from a stranger's.
//!
//! A DM offer has to name the offerer's account, so it travels sealed to the
//! one member it is for, under that member's channel key.
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use ed25519_dalek::{SigningKey, VerifyingKey};
use openmls_rust_crypto::RustCrypto;
use openmls_traits::crypto::OpenMlsCrypto;
use openmls_traits::types::HashType;

const DERIVE_INFO: &[u8] = b"mosh-channel-pseudonym-v1\0";
const SEAL_INFO: &[u8] = b"mosh-channel-dm-offer-v1\0";

/// The key `account` signs with in channel `channel`. Stable for the
/// installation, different in every channel. Remembered as this
/// installation's own, so an invitation aimed at it counts as aimed here.
pub(super) fn derive(account: &SigningKey, channel: &str) -> SigningKey {
    let crypto = RustCrypto::default();
    let prk = crypto
        .hkdf_extract(HashType::Sha2_256, DERIVE_INFO, &account.to_bytes())
        .expect("HKDF-SHA256 extract");
    let seed = crypto
        .hkdf_expand(HashType::Sha2_256, prk.as_slice(), channel.as_bytes(), 32)
        .expect("HKDF-SHA256 expand");
    let key = SigningKey::from_bytes(seed.as_slice().try_into().expect("32 expanded bytes"));
    own()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(key.verifying_key());
    key
}

// Not in api/shared_runtime: the DM runtime, below the api layer, asks it
// whether an invitation is aimed here.
fn own() -> &'static Mutex<HashSet<VerifyingKey>> {
    static OWN: OnceLock<Mutex<HashSet<VerifyingKey>>> = OnceLock::new();
    OWN.get_or_init(Default::default)
}

/// Whether `id` is one of this installation's channel keys, in hex.
pub(crate) fn is_own(id: &str) -> bool {
    let Some(key) = hex::decode(id)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .and_then(|bytes| VerifyingKey::from_bytes(&bytes).ok())
    else {
        return false;
    };
    own()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(&key)
}

/// Seals `plaintext` so only the holder of channel key `target` (hex) opens it.
pub(super) fn seal_to(target: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    crate::account_key::seal_to(target, SEAL_INFO, plaintext)
}

/// Opens what [`seal_to`] sealed to `key`.
pub(super) fn open(key: &SigningKey, sealed: &[u8]) -> Result<Vec<u8>, String> {
    crate::account_key::open_with(key, SEAL_INFO, sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_channel_gets_its_own_key_and_only_its_holder_opens_a_sealed_offer() {
        let account = SigningKey::from_bytes(&[3; 32]);
        let first = derive(&account, "first");
        assert_eq!(first.to_bytes(), derive(&account, "first").to_bytes());
        assert_ne!(first.to_bytes(), derive(&account, "second").to_bytes());
        assert_ne!(first.verifying_key(), account.verifying_key());
        assert!(is_own(&hex::encode_upper(first.verifying_key().as_bytes())));
        assert!(!is_own(&hex::encode(account.verifying_key().as_bytes())));

        let sealed = seal_to(&hex::encode(first.verifying_key().as_bytes()), b"invite").unwrap();
        assert_eq!(open(&first, &sealed).unwrap(), b"invite");
        assert!(open(&derive(&account, "second"), &sealed).is_err());
    }
}
