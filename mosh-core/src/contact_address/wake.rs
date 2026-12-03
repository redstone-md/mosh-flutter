//! Waking an owner phone for a message request (ADR 0056, "Waking an owner
//! phone"). Every device of the account derives one request wake secret
//! from the address; its phones join the request handle the secret yields
//! at their wake service, and the link carries only the handle. A reset
//! revokes the handle of the replaced secret, so the old link wakes no one.
use super::book::{decode, encode};
use super::keys::AddressKeys;
use crate::persistence::{Persistence, PersistenceError};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

/// mosh-wake hashes this label and the secret's text into the handle.
const HANDLE_LABEL: &[u8] = b"mosh-wake-request-v1";
const REVOKE: &str = "wake-revoke:";

/// One address's request wake: `secret` joins and revokes, the handle wakes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RequestWake {
    secret: String,
}

impl RequestWake {
    pub fn of(keys: &AddressKeys) -> Self {
        Self::from_secret(keys.wake)
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        Self {
            secret: URL_SAFE_NO_PAD.encode(secret),
        }
    }

    /// The secret as the wake service takes it, unpadded base64url.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// What the link carries: SHA-256 of the label and the secret's text.
    pub fn handle(&self) -> [u8; 32] {
        Sha256::new()
            .chain_update(HANDLE_LABEL)
            .chain_update(self.secret.as_bytes())
            .finalize()
            .into()
    }
}

/// The request wake secrets of replaced addresses whose handles the wake
/// service has not revoked yet, by address. Each is a row of this device
/// only, kept until the service took the revocation, so a reset reaches
/// the service even if the process ends first.
pub(crate) struct Revocations {
    store: Arc<Persistence>,
    pending: BTreeMap<String, String>,
}

impl Revocations {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            pending: BTreeMap::new(),
        }
    }

    /// Takes a revocation row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        let Some(address) = key.strip_prefix(REVOKE) else {
            return Ok(false);
        };
        self.pending.insert(address.to_string(), decode(row)?);
        Ok(true)
    }

    /// The address `address` with `keys` was replaced: revoke its handle.
    pub(super) fn queue(
        &mut self,
        address: &str,
        keys: &AddressKeys,
    ) -> Result<(), PersistenceError> {
        let secret = RequestWake::of(keys).secret;
        self.store
            .put_contact_address_row(&format!("{REVOKE}{address}"), &encode(&secret)?)?;
        self.pending.insert(address.to_string(), secret);
        Ok(())
    }

    /// `address` is the address again; its handle must keep waking.
    pub(super) fn cancel(&mut self, address: &str) -> Result<(), PersistenceError> {
        if self.pending.remove(address).is_some() {
            self.store
                .delete_contact_address_row(&format!("{REVOKE}{address}"))?;
        }
        Ok(())
    }

    /// The secrets whose handles are still to be revoked.
    pub fn pending(&self) -> impl Iterator<Item = &str> {
        self.pending.values().map(String::as_str)
    }

    /// The service revoked the handle of `secret`.
    pub fn revoked(&mut self, secret: &str) -> Result<(), PersistenceError> {
        let done: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, pending)| pending.as_str() == secret)
            .map(|(address, _)| address.clone())
            .collect();
        for address in done {
            self.cancel(&address)?;
        }
        Ok(())
    }

    /// Drops everything in memory; the rows are gone already.
    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
impl RequestWake {
    /// The request wake of a secret as the bridge hands it out.
    pub fn from_text(secret: &str) -> Self {
        Self {
            secret: secret.to_string(),
        }
    }

    /// The handle as a wake names it.
    pub fn handle_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.handle())
    }
}

#[cfg(test)]
impl super::address::Address {
    /// The link as builds before request wakes rendered it: no flag and no
    /// handle, signed by the same address.
    pub fn link_without_wake(&self) -> Option<String> {
        let state = self.state.as_ref()?;
        let keys = AddressKeys::derive(&state.secret);
        let mut bytes = vec![1, 0];
        bytes.extend(keys.address_public());
        bytes.extend(keys.seal_public);
        bytes.extend(keys.host.verifying_key().to_bytes());
        bytes.push(state.name.len() as u8);
        bytes.extend(state.name.as_bytes());
        Some(super::link::encode(&keys, &keys.route(), bytes))
    }
}
