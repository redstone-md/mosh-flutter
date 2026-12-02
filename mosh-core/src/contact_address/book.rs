//! The `contact_address` table: the address state and the request records.
use super::keys::AddressKeys;
use super::link::{truncate_name, ContactLink};
use super::ContactAddressError;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const STATE: &str = "state";

/// The account's address (ADR 0056). Every key derives from `secret`; a reset
/// draws a new one and increments `generation`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AddressState {
    secret: [u8; 32],
    generation: u64,
    name: String,
    name_revision: u64,
}

/// One installation's view of the table.
pub(crate) struct AddressBook {
    store: Arc<Persistence>,
    state: Option<AddressState>,
}

impl AddressBook {
    pub fn open(store: Arc<Persistence>) -> Result<Self, PersistenceError> {
        let state = store
            .contact_address_rows()?
            .into_iter()
            .find(|(key, _)| key == STATE)
            .map(|(_, row)| decode(&row))
            .transpose()?;
        Ok(Self { store, state })
    }

    /// The keys of the address, once it exists.
    pub fn keys(&self) -> Option<AddressKeys> {
        self.state
            .as_ref()
            .map(|state| AddressKeys::derive(&state.secret))
    }

    /// The link of the address, once it exists.
    pub fn link(&self) -> Option<String> {
        let state = self.state.as_ref()?;
        ContactLink::render(&AddressKeys::derive(&state.secret), &state.name).ok()
    }

    /// The link to show for `name`: the address is created on its first
    /// show, and a changed name is saved under the next name revision.
    pub fn show(&mut self, name: &str) -> Result<String, ContactAddressError> {
        let name = truncate_name(name.trim());
        if name.is_empty() {
            return Err(ContactAddressError::Failed(
                "an address needs a name".into(),
            ));
        }
        let next = match &self.state {
            Some(state) if state.name == name => None,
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
            }),
        };
        if let Some(state) = next {
            self.store
                .put_contact_address_row(STATE, &encode(&state)?)?;
            self.state = Some(state);
        }
        self.link()
            .ok_or_else(|| ContactAddressError::Failed("unreadable address name".into()))
    }

    pub(super) fn store(&self) -> &Persistence {
        &self.store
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
