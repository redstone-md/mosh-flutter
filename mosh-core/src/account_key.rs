//! The installation's account key: the key behind its [`AccountId`] that
//! signs invitations, KeyPackages, org envelopes and channel proofs
//! (ADR 0059).
//!
//! Mosh keeps this key itself. Moss never sees it: every Moss node is born
//! with a fresh network key of its own, so a node id says nothing about the
//! account it serves. The host registers where the key is stored once per
//! process; a process without a store gets a fresh key per node, the way a
//! test installation without persistence always has.

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;

use crate::account_id::AccountId;

/// Where the account key is kept. `load` answers `Ok(None)` only when no
/// key was ever saved: a failed read must not mint a new account.
pub trait AccountKeyStore: Send + Sync {
    fn load_account_key(&self) -> Result<Option<Vec<u8>>, String>;
    fn save_account_key(&self, bytes: &[u8]) -> Result<(), String>;
}

// Not in api/shared_runtime: moss_ffi, below the api layer, reads the key
// for every node it starts.
static STORE: Mutex<Option<Arc<dyn AccountKeyStore>>> = Mutex::new(None);

/// Register the store the account key lives in. Call before any node starts.
pub fn set_account_keystore(store: Arc<dyn AccountKeyStore>) {
    *lock() = Some(store);
}

fn lock() -> std::sync::MutexGuard<'static, Option<Arc<dyn AccountKeyStore>>> {
    STORE.lock().unwrap_or_else(|error| error.into_inner())
}

/// The account key from the registered store, created and saved the first
/// time. Without a store, a fresh key nobody keeps.
pub(crate) fn load_or_create() -> Result<SigningKey, String> {
    Ok(stored_signer()?.unwrap_or_else(|| SigningKey::generate(&mut OsRng)))
}

/// The account key from the registered store, created and saved the first
/// time, whether or not a node runs. `None` without a store: such a process
/// has no account key apart from each node's own.
pub(crate) fn stored_signer() -> Result<Option<SigningKey>, String> {
    // Held across the load and the save, so two first uses mint one key.
    let store = lock();
    let Some(store) = store.as_ref() else {
        return Ok(None);
    };
    if let Some(blob) = store.load_account_key()? {
        return decode(&blob).map(Some).map_err(|error| error.to_string());
    }
    let key = SigningKey::generate(&mut OsRng);
    store.save_account_key(&encode(&key))?;
    Ok(Some(key))
}

/// The account of the registered store's key, without creating one.
pub fn stored_account() -> Option<AccountId> {
    let store = lock().clone()?;
    let blob = store.load_account_key().ok()??;
    decode(&blob).ok().map(|key| AccountId::of_signer(&key))
}

const VERSION: u8 = 1;
// Moss's identity layout, so a key stored by an older build still reads:
// [1][ed25519 seed 32][ed25519 public 32][64 bytes Mosh does not use].
const LEN: usize = 129;

#[derive(Debug)]
pub struct InvalidAccountKey(&'static str);

impl std::fmt::Display for InvalidAccountKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "account key invalid: {}", self.0)
    }
}

impl std::error::Error for InvalidAccountKey {}

/// The stored account key. The embedded public half is cross-checked, so a
/// corrupted blob fails closed instead of signing as someone else.
pub fn decode(blob: &[u8]) -> Result<SigningKey, InvalidAccountKey> {
    if blob.len() != LEN {
        return Err(InvalidAccountKey("length"));
    }
    if blob[0] != VERSION {
        return Err(InvalidAccountKey("version"));
    }
    let seed: [u8; 32] = blob[1..33].try_into().expect("slice length checked");
    let key = SigningKey::from_bytes(&seed);
    if key.verifying_key().to_bytes() != blob[33..65] {
        return Err(InvalidAccountKey("public key mismatch"));
    }
    Ok(key)
}

pub fn encode(key: &SigningKey) -> Vec<u8> {
    let mut blob = Vec::with_capacity(LEN);
    blob.push(VERSION);
    blob.extend_from_slice(&key.to_bytes());
    blob.extend_from_slice(&key.verifying_key().to_bytes());
    blob.resize(LEN, 0);
    blob
}

/// Seals `plaintext` so only the holder of the Ed25519 key `public_hex` (an
/// account or channel key) opens it, with HPKE on the key's X25519 twin.
pub(crate) fn seal_to(public_hex: &str, info: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let bytes: [u8; 32] = hex::decode(public_hex)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("key is not 32 hex bytes")?;
    let public = ed25519_dalek::VerifyingKey::from_bytes(&bytes)
        .map_err(|error| error.to_string())?
        .to_montgomery()
        .to_bytes();
    crate::contact_address::hpke_seal(&public, info, plaintext)
}

/// Opens what [`seal_to`] sealed to `key`'s public half.
pub(crate) fn open_with(key: &SigningKey, info: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    crate::contact_address::hpke_open(&key.to_scalar_bytes(), info, sealed)
}

#[cfg(test)]
pub(crate) struct RestoreKeystore(Option<Arc<dyn AccountKeyStore>>);

#[cfg(test)]
impl Drop for RestoreKeystore {
    fn drop(&mut self) {
        *lock() = self.0.take();
    }
}

/// Swap the registered store for a test and put the old one back on drop.
#[cfg(test)]
pub(crate) fn replace_test_keystore(store: Option<Arc<dyn AccountKeyStore>>) -> RestoreKeystore {
    RestoreKeystore(std::mem::replace(&mut *lock(), store))
}

/// Forget the registered store, the way a process exit does.
#[cfg(test)]
pub(crate) fn clear_test_keystore() {
    *lock() = None;
}

/// Leaves the store as it is now and puts it back on drop, for a test that
/// arms it along the way.
#[cfg(test)]
pub(crate) fn preserve_test_keystore() -> RestoreKeystore {
    RestoreKeystore(lock().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_reads_back_as_the_same_key() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        assert_eq!(decode(&encode(&key)).unwrap(), key);
    }

    #[test]
    fn a_corrupted_key_is_refused() {
        assert!(decode(&[0u8; LEN]).is_err());
        assert!(decode(&[1u8; 64]).is_err());
        let mut blob = encode(&SigningKey::from_bytes(&[7u8; 32]));
        blob[33] ^= 0xff;
        assert!(decode(&blob).is_err());
    }

    struct Failing;

    impl AccountKeyStore for Failing {
        fn load_account_key(&self) -> Result<Option<Vec<u8>>, String> {
            Err("disk".into())
        }
        fn save_account_key(&self, _bytes: &[u8]) -> Result<(), String> {
            panic!("a failed read must not replace the account")
        }
    }

    #[test]
    fn a_failed_read_does_not_mint_a_new_account() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _restore = replace_test_keystore(Some(Arc::new(Failing)));
        assert!(load_or_create().is_err());
    }
}
