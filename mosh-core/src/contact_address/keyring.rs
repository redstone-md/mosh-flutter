//! Finding a generation's keys (ADR 0056, "Reset"): requests arrive through
//! the current address and through retired ones that still have requests,
//! so a frame, a request or a link is matched against all of them.
use super::address::AddressState;
use super::generations::Generations;
use super::keys::AddressKeys;

/// The current secret and the retired ones of the account's address.
pub(crate) struct Keyring<'a> {
    current: Option<&'a AddressState>,
    generations: &'a Generations,
}

impl<'a> Keyring<'a> {
    pub(super) fn new(current: Option<&'a AddressState>, generations: &'a Generations) -> Self {
        Self {
            current,
            generations,
        }
    }

    /// The keys of the generation named `address`, current or retired.
    pub fn keys_for(&self, address: &str) -> Option<AddressKeys> {
        self.all()
            .find(|(name, _)| name == address)
            .map(|(_, keys)| keys)
    }

    /// Whether `address_key` is this account's address, current or of any
    /// earlier generation.
    pub fn owns(&self, address_key: &[u8; 32]) -> bool {
        self.generations.was(&hex::encode(address_key))
            || self
                .all()
                .any(|(_, keys)| keys.address_public() == *address_key)
    }

    /// The generation whose request channel is `channel`, with its keys.
    pub fn generation_on(&self, channel: &str) -> Option<(String, AddressKeys)> {
        self.all()
            .find(|(_, keys)| keys.route().request_channel() == channel)
    }

    /// The current and retired generations, by address.
    pub fn all(&self) -> impl Iterator<Item = (String, AddressKeys)> + 'a {
        self.current
            .map(|state| state.secret)
            .into_iter()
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
}
