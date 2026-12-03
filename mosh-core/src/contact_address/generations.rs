//! Earlier address generations (ADR 0056, "Reset"). A reset draws a new
//! secret and increments the generation. The retired secret is kept only
//! while requests that came through it wait for a decision, so they can
//! still be answered; the address key of every earlier generation is kept
//! for good, so the account still knows its old links as its own.
//!
//! Each device also keeps, for itself, the request wake secret of every
//! generation it saw replaced, until the wake service revoked its handle,
//! so the old link wakes no phone (ADR 0056, "Waking an owner phone").
//!
//! A generation is named by its address key, not by its counter: linked
//! devices that reset at the same time hold two secrets of one generation
//! until their states merge, and a request must still find the secret it
//! came through.
use super::book::{decode, encode};
use super::keys::AddressKeys;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const RETIRED: &str = "retired:";
const PAST: &str = "past:";
/// A row of this device only; sync pages never carry it.
const UNREVOKED: &str = "wake-revoke:";

/// A secret that is no longer the address but still has requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Retired {
    pub generation: u64,
    pub secret: [u8; 32],
}

/// The name of a generation: the hex of its address key.
pub(super) fn address_of(secret: &[u8; 32]) -> String {
    hex::encode(AddressKeys::derive(secret).address_public())
}

fn retired_key(address: &str) -> String {
    format!("{RETIRED}{address}")
}

fn unrevoked_key(address: &str) -> String {
    format!("{UNREVOKED}{address}")
}

/// The generations before the current one: retired secrets, by address,
/// the addresses of all of them, and the request wake secrets still to be
/// revoked, by address.
pub(crate) struct Generations {
    store: Arc<Persistence>,
    retired: BTreeMap<String, Retired>,
    past: BTreeSet<String>,
    unrevoked: BTreeMap<String, String>,
}

impl Generations {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            retired: BTreeMap::new(),
            past: BTreeSet::new(),
            unrevoked: BTreeMap::new(),
        }
    }

    /// Takes a generation row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(address) = key.strip_prefix(RETIRED) {
            self.retired.insert(address.to_string(), decode(row)?);
        } else if let Some(address) = key.strip_prefix(PAST) {
            self.past.insert(address.to_string());
        } else if let Some(address) = key.strip_prefix(UNREVOKED) {
            self.unrevoked.insert(address.to_string(), decode(row)?);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Keeps a secret other than `current` while `has_requests` says
    /// requests came through it; one without is forgotten. Its address is
    /// remembered either way.
    pub(super) fn retire(
        &mut self,
        retired: Retired,
        current: Option<&str>,
        has_requests: impl Fn(&str) -> bool,
    ) -> Result<(), PersistenceError> {
        let address = address_of(&retired.secret);
        if current == Some(address.as_str()) {
            return Ok(());
        }
        self.remember(address.clone(), current)?;
        if !has_requests(&address) || self.retired.contains_key(&address) {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&retired_key(&address), &encode(&retired)?)?;
        self.retired.insert(address, retired);
        Ok(())
    }

    /// Keeps the name of an address this account no longer uses. Each is
    /// one small row, kept for good and synced to linked devices.
    pub fn remember(
        &mut self,
        address: String,
        current: Option<&str>,
    ) -> Result<(), PersistenceError> {
        if self.past.contains(&address) || current == Some(address.as_str()) {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{PAST}{address}"), &encode(&())?)?;
        self.past.insert(address);
        Ok(())
    }

    /// `address` became the current address again, so it is not retired
    /// and its request wake handle must keep waking.
    pub fn restore(&mut self, address: &str) -> Result<(), PersistenceError> {
        if self.retired.remove(address).is_some() {
            self.store
                .delete_contact_address_row(&retired_key(address))?;
        }
        if self.unrevoked.remove(address).is_some() {
            self.store
                .delete_contact_address_row(&unrevoked_key(address))?;
        }
        Ok(())
    }

    /// `address`, with the request wake secret `wake_secret`, was replaced:
    /// its handle is to be revoked. Only once the new address is saved.
    pub(super) fn revoke(
        &mut self,
        address: String,
        wake_secret: String,
    ) -> Result<(), PersistenceError> {
        self.store
            .put_contact_address_row(&unrevoked_key(&address), &encode(&wake_secret)?)?;
        self.unrevoked.insert(address, wake_secret);
        Ok(())
    }

    /// The request wake secrets whose handles are still to be revoked.
    pub fn unrevoked(&self) -> impl Iterator<Item = &str> {
        self.unrevoked.values().map(String::as_str)
    }

    /// The wake service revoked the handle of `wake_secret`.
    pub fn revoked(&mut self, wake_secret: &str) -> Result<(), PersistenceError> {
        let done: Vec<String> = self
            .unrevoked
            .iter()
            .filter(|(_, pending)| pending.as_str() == wake_secret)
            .map(|(address, _)| address.clone())
            .collect();
        for address in done {
            self.store
                .delete_contact_address_row(&unrevoked_key(&address))?;
            self.unrevoked.remove(&address);
        }
        Ok(())
    }

    /// Forgets every retired secret `has_requests` no longer needs, however
    /// its last request was decided.
    pub fn forget_decided(
        &mut self,
        has_requests: impl Fn(&str) -> bool,
    ) -> Result<(), PersistenceError> {
        let decided: Vec<String> = self
            .retired
            .keys()
            .filter(|address| !has_requests(address))
            .cloned()
            .collect();
        for address in decided {
            self.store
                .delete_contact_address_row(&retired_key(&address))?;
            self.retired.remove(&address);
        }
        Ok(())
    }

    /// Whether `address` was this account's address once.
    pub fn was(&self, address: &str) -> bool {
        self.past.contains(address)
    }

    /// The addresses of earlier generations.
    pub fn past(&self) -> impl Iterator<Item = &String> {
        self.past.iter()
    }

    /// The retired secrets, by address.
    pub(super) fn retired(&self) -> impl Iterator<Item = (&String, &Retired)> {
        self.retired.iter()
    }

    /// Drops everything in memory; the rows are gone already.
    pub fn clear(&mut self) {
        self.retired.clear();
        self.past.clear();
        self.unrevoked.clear();
    }
}
