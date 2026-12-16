//! Earlier address generations (ADR 0056, "Reset"). A reset draws a new
//! secret and increments the generation. The retired secret is kept only
//! while requests that came through it wait for a decision, so they can
//! still be answered; the address key of every earlier generation is kept
//! for good, so the account still knows its old links as its own.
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

/// The generations before the current one: retired secrets, by address,
/// and the addresses of all of them.
pub(crate) struct Generations {
    store: Arc<Persistence>,
    retired: BTreeMap<String, Retired>,
    past: BTreeSet<String>,
}

impl Generations {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            retired: BTreeMap::new(),
            past: BTreeSet::new(),
        }
    }

    /// Takes a generation row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(address) = key.strip_prefix(RETIRED) {
            self.retired.insert(address.to_string(), decode(row)?);
        } else if let Some(address) = key.strip_prefix(PAST) {
            self.past.insert(address.to_string());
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

    /// `address` became the current address again, so it is not retired.
    pub fn restore(&mut self, address: &str) -> Result<(), PersistenceError> {
        if self.retired.contains_key(address) {
            // The row goes first: a delete that fails keeps the secret here
            // as storage keeps it.
            self.store
                .delete_contact_address_row(&retired_key(address))?;
            self.retired.remove(address);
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
    }
}
