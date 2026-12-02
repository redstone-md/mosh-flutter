//! The `contact_address` table: the address state and the request records.
use super::decisions::Decisions;
use super::generations::{self, Retired};
use super::keys::AddressKeys;
use super::link::{truncate_name, ContactLink};
use super::records::Requests;
use super::ContactAddressError;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) const STATE: &str = "state";
/// The name this installation last asked the address to show. It stays on
/// this installation: linked devices may go by different names.
const ASKED: &str = "asked";

/// The account's address (ADR 0056). Every key derives from `secret`; a reset
/// draws a new one and increments `generation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AddressState {
    pub secret: [u8; 32],
    pub generation: u64,
    pub name: String,
    pub name_revision: u64,
    /// The account the address belongs to, once a device-link runtime
    /// named it; empty before. Linked devices never exchange it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
}

/// One installation's view of the table.
pub(crate) struct AddressBook {
    pub(super) store: Arc<Persistence>,
    pub(super) state: Option<AddressState>,
    pub(super) requests: Requests,
    pub(super) decisions: Decisions,
    /// Secrets of earlier generations that still have undecided requests,
    /// by address.
    pub(super) retired: BTreeMap<String, Retired>,
    /// Addresses of every earlier generation, by the hex of their key.
    pub(super) past: BTreeSet<String>,
    asked: Option<String>,
    pub(super) siblings: super::siblings::Siblings,
}

impl AddressBook {
    pub fn open(store: Arc<Persistence>) -> Result<Self, PersistenceError> {
        let mut book = Self {
            store: store.clone(),
            state: None,
            requests: Default::default(),
            decisions: Default::default(),
            retired: BTreeMap::new(),
            past: BTreeSet::new(),
            asked: None,
            siblings: Default::default(),
        };
        for (key, row) in store.contact_address_rows()? {
            if key == STATE {
                book.state = Some(decode(&row)?);
            } else if key == ASKED {
                book.asked = Some(decode(&row)?);
            } else if let Some(address) = generations::retired_address(&key) {
                book.retired.insert(address.to_string(), decode(&row)?);
            } else if let Some(address) = generations::past_address(&key) {
                book.past.insert(address.to_string());
            } else if !book.decisions.load(&key, &row)? {
                book.requests.load(&key, &row)?;
            }
        }
        Ok(book)
    }

    /// The owner name the link shows, once the address exists.
    pub fn name(&self) -> Option<&str> {
        self.state.as_ref().map(|state| state.name.as_str())
    }

    /// The link of the address, once it exists.
    pub fn link(&self) -> Option<String> {
        let state = self.state.as_ref()?;
        ContactLink::render(&AddressKeys::derive(&state.secret), &state.name).ok()
    }

    /// The link to show for `name`: the address is created on its first
    /// show. A name this installation did not ask for before is saved under
    /// the next name revision; a name a linked device chose stays until this
    /// installation's own name changes.
    pub fn show(&mut self, name: &str) -> Result<String, ContactAddressError> {
        let name = truncate_name(name.trim());
        if name.is_empty() {
            return Err(ContactAddressError::Failed(
                "an address needs a name".into(),
            ));
        }
        let renamed = self.asked.as_deref().is_some_and(|asked| asked != name);
        let next = match &self.state {
            Some(state) if state.name == name || !renamed => None,
            Some(state) => Some(AddressState {
                name: name.to_string(),
                name_revision: state.name_revision + 1,
                ..state.clone()
            }),
            None => Some(AddressState {
                secret: rand::random(),
                generation: 0,
                name: name.to_string(),
                name_revision: 0,
                account: self.siblings.account().to_string(),
            }),
        };
        if let Some(state) = next {
            self.store
                .put_contact_address_row(STATE, &encode(&state)?)?;
            self.state = Some(state);
        }
        if self.asked.as_deref() != Some(name) {
            self.store.put_contact_address_row(ASKED, &encode(&name)?)?;
            self.asked = Some(name.to_string());
        }
        self.link()
            .ok_or_else(|| ContactAddressError::Failed("unreadable address name".into()))
    }
}

pub(super) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, PersistenceError> {
    serde_json::to_vec(value).map_err(|error| PersistenceError::Json(error.to_string()))
}

pub(super) fn decode<T: for<'de> Deserialize<'de>>(row: &[u8]) -> Result<T, PersistenceError> {
    serde_json::from_slice(row).map_err(|error| PersistenceError::Json(error.to_string()))
}

#[cfg(test)]
#[path = "book_tests.rs"]
mod tests;
