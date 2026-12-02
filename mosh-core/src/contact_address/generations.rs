//! Address generations (ADR 0056, "Reset"). A reset draws a new secret and
//! increments the generation. The retired secret is kept only while requests
//! that came through it wait for a decision, so they can still be answered.
//!
//! A generation is named by its address key, not by its counter: linked
//! devices that reset at the same time hold two secrets of one generation
//! until their states merge, and a request must still find the secret it
//! came through.
use super::book::{encode, AddressBook, AddressState, STATE};
use super::keys::AddressKeys;
use super::ContactAddressError;
use crate::persistence::PersistenceError;
use serde::{Deserialize, Serialize};

const RETIRED: &str = "retired:";

/// A secret that is no longer the address but still has requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Retired {
    pub generation: u64,
    pub secret: [u8; 32],
}

/// The address a retired secret's row key names.
pub(super) fn retired_address(key: &str) -> Option<&str> {
    key.strip_prefix(RETIRED)
}

fn retired_key(address: &str) -> String {
    format!("{RETIRED}{address}")
}

/// The name of a generation: the hex of its address key.
pub(super) fn address_of(secret: &[u8; 32]) -> String {
    hex::encode(AddressKeys::derive(secret).address_public())
}

impl AddressBook {
    /// Replaces the address with a new one under the same name and returns
    /// its link. Links of the old one admit no one new.
    pub fn reset(&mut self) -> Result<String, ContactAddressError> {
        let state = self
            .state
            .clone()
            .ok_or_else(|| ContactAddressError::Failed("no contact address to reset".into()))?;
        let next = AddressState {
            secret: rand::random(),
            generation: state.generation + 1,
            ..state
        };
        self.replace_state(next)?;
        self.link()
            .ok_or_else(|| ContactAddressError::Failed("unreadable address name".into()))
    }

    /// Makes `next` the address. The one it replaces is kept as retired
    /// while requests that came through it wait for a decision.
    pub(super) fn replace_state(&mut self, next: AddressState) -> Result<(), PersistenceError> {
        if let Some(state) = self.state.take() {
            if state.secret != next.secret {
                self.retire(Retired {
                    generation: state.generation,
                    secret: state.secret,
                })?;
            }
        }
        let address = address_of(&next.secret);
        if self.retired.remove(&address).is_some() {
            self.store
                .delete_contact_address_row(&retired_key(&address))?;
        }
        self.store.put_contact_address_row(STATE, &encode(&next)?)?;
        self.state = Some(next);
        Ok(())
    }

    /// Keeps a secret that still has requests; one without is forgotten.
    pub(super) fn retire(&mut self, retired: Retired) -> Result<(), PersistenceError> {
        let address = address_of(&retired.secret);
        if self.current_address().as_deref() == Some(address.as_str())
            || !self.has_requests(&address)
            || self.retired.contains_key(&address)
        {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&retired_key(&address), &encode(&retired)?)?;
        self.retired.insert(address, retired);
        Ok(())
    }

    /// The address new requests come through, once it exists.
    pub fn current_address(&self) -> Option<String> {
        self.state.as_ref().map(|state| address_of(&state.secret))
    }

    /// The keys of the generation named `address`, current or retired.
    pub fn keys_for(&self, address: &str) -> Option<AddressKeys> {
        self.generations()
            .find(|(name, _)| name == address)
            .map(|(_, keys)| keys)
    }

    /// Whether `address_key` is this account's address, current or retired.
    pub fn owns(&self, address_key: &[u8; 32]) -> bool {
        self.generations()
            .any(|(_, keys)| keys.address_public() == *address_key)
    }

    /// The generation whose request channel is `channel`, with its keys.
    pub fn generation_on(&self, channel: &str) -> Option<(String, AddressKeys)> {
        self.generations()
            .find(|(_, keys)| keys.route().request_channel() == channel)
    }

    /// The generations to host: the current one and every retired one with
    /// undecided requests. Retired ones without requests are forgotten here,
    /// however their last request was decided.
    pub fn hosted_generations(&mut self) -> Result<Vec<AddressKeys>, PersistenceError> {
        let decided: Vec<String> = self
            .retired
            .keys()
            .filter(|address| !self.has_requests(address))
            .cloned()
            .collect();
        for address in decided {
            self.store
                .delete_contact_address_row(&retired_key(&address))?;
            self.retired.remove(&address);
        }
        Ok(self.generations().map(|(_, keys)| keys).collect())
    }

    fn generations(&self) -> impl Iterator<Item = (String, AddressKeys)> + '_ {
        self.state
            .iter()
            .map(|state| state.secret)
            .chain(self.retired.values().map(|retired| retired.secret))
            .map(|secret| {
                let keys = AddressKeys::derive(&secret);
                (hex::encode(keys.address_public()), keys)
            })
    }

    fn has_requests(&self, address: &str) -> bool {
        self.requests
            .incoming
            .values()
            .any(|request| request.address == address)
    }
}
