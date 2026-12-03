//! The account's address (ADR 0056): its state, the link it shows and the
//! generations it went through.
use super::book::{decode, encode};
use super::generations::{address_of, Generations, Retired};
use super::keys::AddressKeys;
use super::link::{truncate_name, ContactLink};
use super::wake_rotations::{WakeRotation, WakeRotations};
use super::ContactAddressError;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const STATE: &str = "state";
/// The name this installation last asked the address to show. It stays on
/// this installation: linked devices may go by different names.
pub(super) const ASKED: &str = "asked";

/// The account's address. Every key derives from `secret`; a reset draws a
/// new one and increments `generation`.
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

impl AddressState {
    /// A new address of `account`, shown under `name`.
    fn new(name: &str, account: &str) -> Self {
        Self {
            secret: rand::random(),
            generation: 0,
            name: name.to_string(),
            name_revision: 0,
            account: account.to_string(),
        }
    }

    /// The same address under `name`, as its next name revision.
    fn renamed(&self, name: &str) -> Self {
        Self {
            name: name.to_string(),
            name_revision: self.name_revision + 1,
            ..self.clone()
        }
    }

    /// A new secret under the same name, as the next generation.
    fn next_generation(&self) -> Self {
        Self {
            secret: rand::random(),
            generation: self.generation + 1,
            ..self.clone()
        }
    }
}

/// The address with its earlier generations.
pub(crate) struct Address {
    store: Arc<Persistence>,
    /// Changed only through [`Address::replace`] and the name.
    pub(super) state: Option<AddressState>,
    asked: Option<String>,
    pub generations: Generations,
    rotations: WakeRotations,
}

impl Address {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            generations: Generations::new(store.clone()),
            rotations: WakeRotations::new(store.clone()),
            store,
            state: None,
            asked: None,
        }
    }

    /// Takes an address row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        match key {
            STATE => self.state = Some(decode(row)?),
            ASKED => self.asked = Some(decode(row)?),
            _ if self.rotations.load(key, row)? => {}
            _ => return self.generations.load(key, row),
        }
        Ok(true)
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

    /// The link to show for `name`: the address of `account` is created on
    /// its first show. A name this installation did not ask for before is
    /// saved under the next name revision; a name a linked device chose
    /// stays until this installation's own name changes.
    pub fn show(&mut self, name: &str, account: &str) -> Result<String, ContactAddressError> {
        let name = truncate_name(name.trim());
        if name.is_empty() {
            return Err(ContactAddressError::Failed(
                "an address needs a name".into(),
            ));
        }
        let renamed = self.asked.as_deref().is_some_and(|asked| asked != name);
        let next = match &self.state {
            Some(state) if state.name == name || !renamed => None,
            Some(state) => Some(state.renamed(name)),
            None => Some(AddressState::new(name, account)),
        };
        if let Some(state) = next {
            self.save(state)?;
        }
        if self.asked.as_deref() != Some(name) {
            self.store.put_contact_address_row(ASKED, &encode(&name)?)?;
            self.asked = Some(name.to_string());
        }
        self.shown_link()
    }

    /// Replaces the address with a new one under the same name and returns
    /// its link. Links of the old one admit no one new.
    pub fn reset(
        &mut self,
        has_requests: impl Fn(&str) -> bool,
    ) -> Result<String, ContactAddressError> {
        let next = self
            .state
            .as_ref()
            .ok_or_else(|| ContactAddressError::Failed("no contact address to reset".into()))?
            .next_generation();
        self.replace(next, has_requests)?;
        self.shown_link()
    }

    /// Makes `next` the address. The one it replaces is remembered, kept
    /// as retired while requests that came through it wait, and its request
    /// wake handle is to be rotated onto the new one.
    pub(super) fn replace(
        &mut self,
        next: AddressState,
        has_requests: impl Fn(&str) -> bool,
    ) -> Result<(), PersistenceError> {
        let address = address_of(&next.secret);
        // The old state stays until the new one is saved, so a failed write
        // leaves the running account with its address.
        let replaced = self
            .state
            .clone()
            .filter(|state| state.secret != next.secret);
        if let Some(state) = &replaced {
            let retired = Retired {
                generation: state.generation,
                secret: state.secret,
            };
            self.generations
                .retire(retired, Some(&address), has_requests)?;
        }
        self.generations.restore(&address)?;
        self.rotations.cancel(&address)?;
        self.save(next)?;
        // Only once the old address is gone may its request wake handle go.
        match replaced {
            Some(state) => self.rotations.queue(
                address_of(&state.secret),
                AddressKeys::derive(&state.secret).wake_secret(),
            ),
            None => Ok(()),
        }
    }

    /// Names the account an address without one belongs to. Returns false
    /// when the address belongs to another account.
    pub fn bind(&mut self, account: &str) -> Result<bool, PersistenceError> {
        match &self.state {
            Some(state) if state.account.is_empty() => {
                let bound = AddressState {
                    account: account.to_string(),
                    ..state.clone()
                };
                self.save(bound)?;
                Ok(true)
            }
            Some(state) => Ok(state.account == account),
            None => Ok(true),
        }
    }

    /// The address new requests come through, once it exists.
    pub fn current(&self) -> Option<String> {
        self.state.as_ref().map(|state| address_of(&state.secret))
    }

    /// The keys of the generation named `address`, current or retired.
    pub fn keys_for(&self, address: &str) -> Option<AddressKeys> {
        self.keys()
            .find(|(name, _)| name == address)
            .map(|(_, keys)| keys)
    }

    /// Whether `address_key` is this account's address, current or of any
    /// earlier generation.
    pub fn owns(&self, address_key: &[u8; 32]) -> bool {
        self.generations.was(&hex::encode(address_key))
            || self
                .keys()
                .any(|(_, keys)| keys.address_public() == *address_key)
    }

    /// The generation whose request channel is `channel`, with its keys.
    pub fn generation_on(&self, channel: &str) -> Option<(String, AddressKeys)> {
        self.keys()
            .find(|(_, keys)| keys.route().request_channel() == channel)
    }

    /// The generations to host: the current one and every retired one that
    /// `has_requests` still needs.
    pub fn hosted(
        &mut self,
        has_requests: impl Fn(&str) -> bool,
    ) -> Result<Vec<AddressKeys>, PersistenceError> {
        self.generations.forget_decided(has_requests)?;
        Ok(self.keys().map(|(_, keys)| keys).collect())
    }

    /// Drops the address and its generations from memory; the rows are
    /// gone already.
    pub fn clear(&mut self) {
        self.state = None;
        self.generations.clear();
        self.rotations.clear();
    }

    /// The secret the account's phones join the address's request wake
    /// handle with, once the address exists.
    pub fn wake_secret(&self) -> Option<String> {
        let state = self.state.as_ref()?;
        Some(AddressKeys::derive(&state.secret).wake_secret())
    }

    /// The request wake handles of replaced addresses to rotate onto the
    /// current one's; none before the address exists.
    pub fn wake_rotations(&self) -> Vec<WakeRotation> {
        let (Some(address), Some(new)) = (self.current(), self.wake_secret()) else {
            return Vec::new();
        };
        self.rotations.due(&self.generations, (&address, &new))
    }

    /// The wake service rotated the handle of the request wake secret `from`.
    pub fn wake_rotated(&mut self, from: &str) -> Result<(), PersistenceError> {
        self.rotations.rotated(from)
    }

    /// The current and retired generations, by address.
    fn keys(&self) -> impl Iterator<Item = (String, AddressKeys)> + '_ {
        self.state
            .iter()
            .map(|state| state.secret)
            .chain(
                self.generations
                    .retired()
                    .map(|(_, retired)| retired.secret),
            )
            .map(|secret| {
                let keys = AddressKeys::derive(&secret);
                (hex::encode(keys.address_public()), keys)
            })
    }

    fn save(&mut self, state: AddressState) -> Result<(), PersistenceError> {
        self.store
            .put_contact_address_row(STATE, &encode(&state)?)?;
        self.state = Some(state);
        Ok(())
    }

    fn shown_link(&self) -> Result<String, ContactAddressError> {
        self.link()
            .ok_or_else(|| ContactAddressError::Failed("unreadable address name".into()))
    }
}

#[cfg(test)]
impl Address {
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
