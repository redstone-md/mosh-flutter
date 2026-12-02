//! Address generations (ADR 0056, "Reset"). A reset draws a new secret and
//! increments the generation. The retired secret is kept only while requests
//! that came through it wait for a decision, so they can still be answered.
use super::book::{encode, AddressBook, AddressState, STATE};
use super::keys::AddressKeys;
use super::ContactAddressError;
use crate::persistence::PersistenceError;

const RETIRED: &str = "old:";

/// The generation a retired secret's row key names.
pub(super) fn retired_generation(key: &str) -> Option<u64> {
    key.strip_prefix(RETIRED)?.parse().ok()
}

fn retired_key(generation: u64) -> String {
    format!("{RETIRED}{generation}")
}

impl AddressBook {
    /// Replaces the address with a new one under the same name and returns
    /// its link. Links of the old one admit no one new.
    pub fn reset(&mut self) -> Result<String, ContactAddressError> {
        let state = self
            .state
            .clone()
            .ok_or_else(|| ContactAddressError::Failed("no contact address to reset".into()))?;
        if self.has_requests(state.generation) {
            self.store
                .put_contact_address_row(&retired_key(state.generation), &encode(&state.secret)?)?;
            self.retired.insert(state.generation, state.secret);
        }
        let next = AddressState {
            secret: rand::random(),
            generation: state.generation + 1,
            ..state
        };
        self.store.put_contact_address_row(STATE, &encode(&next)?)?;
        self.state = Some(next);
        self.link()
            .ok_or_else(|| ContactAddressError::Failed("unreadable address name".into()))
    }

    /// The generation new requests come through, once the address exists.
    pub fn generation(&self) -> Option<u64> {
        self.state.as_ref().map(|state| state.generation)
    }

    /// The keys of `generation`, current or retired.
    pub fn keys_of(&self, generation: u64) -> Option<AddressKeys> {
        match self.generation() {
            Some(current) if current == generation => self.keys(),
            _ => self.retired.get(&generation).map(AddressKeys::derive),
        }
    }

    /// Whether `address_key` is this account's address, current or retired.
    pub fn owns(&self, address_key: &[u8; 32]) -> bool {
        self.generations()
            .any(|(_, keys)| keys.address_public() == *address_key)
    }

    /// The generation whose request channel is `channel`, with its keys.
    pub fn generation_on(&self, channel: &str) -> Option<(u64, AddressKeys)> {
        self.generations()
            .find(|(_, keys)| keys.route().request_channel() == channel)
    }

    /// The generations to host: the current one and every retired one with
    /// undecided requests. Retired ones without requests are forgotten here,
    /// however their last request was decided.
    pub fn hosted_generations(&mut self) -> Result<Vec<AddressKeys>, PersistenceError> {
        let decided: Vec<u64> = self
            .retired
            .keys()
            .copied()
            .filter(|generation| !self.has_requests(*generation))
            .collect();
        for generation in decided {
            self.store
                .delete_contact_address_row(&retired_key(generation))?;
            self.retired.remove(&generation);
        }
        Ok(self.generations().map(|(_, keys)| keys).collect())
    }

    fn generations(&self) -> impl Iterator<Item = (u64, AddressKeys)> + '_ {
        let current = self
            .state
            .iter()
            .map(|state| (state.generation, state.secret));
        let retired = self
            .retired
            .iter()
            .map(|(generation, secret)| (*generation, *secret));
        current
            .chain(retired)
            .map(|(generation, secret)| (generation, AddressKeys::derive(&secret)))
    }

    fn has_requests(&self, generation: u64) -> bool {
        self.requests
            .incoming
            .values()
            .any(|request| request.generation == generation)
    }
}
