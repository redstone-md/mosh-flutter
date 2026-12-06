//! Where an installation answers over Tor (MOSH-175).
//!
//! Every installation hosts one onion service. Its v3 address is the public
//! key of the service identity, so it travels as 32 bytes in compact
//! invitations and as `<base32>.onion` everywhere else. Like a Moss node id it
//! says where someone is, never who they are (ADR 0057).

use std::fmt;
use std::str::FromStr;

use safelog::DisplayRedacted as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tor_hscrypto::pk::HsId;

/// A validated v3 onion address. Serialized as `<base32>.onion`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct OnionAddress(HsId);

impl OnionAddress {
    /// The service identity key, the form compact invitations carry.
    pub fn to_bytes(self) -> [u8; 32] {
        let mut bytes = [0; 32];
        bytes.copy_from_slice(self.0.as_ref());
        bytes
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(HsId::from(bytes))
    }
}

impl From<HsId> for OnionAddress {
    fn from(id: HsId) -> Self {
        Self(id)
    }
}

impl FromStr for OnionAddress {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        HsId::from_str(&raw.to_ascii_lowercase())
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

/// The full address. arti redacts an `HsId` in its own `Display`; a link or
/// a frame needs every character.
impl fmt::Display for OnionAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0.display_unredacted())
    }
}

impl fmt::Debug for OnionAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "OnionAddress({self})")
    }
}

impl Serialize for OnionAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for OnionAddress {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_survives_text_bytes_and_json() {
        let address = OnionAddress::from_bytes([7; 32]);
        let text = address.to_string();
        assert!(text.ends_with(".onion") && text.len() == 62, "{text}");
        assert_eq!(text.parse::<OnionAddress>(), Ok(address));
        assert_eq!(OnionAddress::from_bytes(address.to_bytes()), address);
        let json = serde_json::to_string(&address).unwrap();
        assert_eq!(
            serde_json::from_str::<OnionAddress>(&json).unwrap(),
            address
        );
    }

    #[test]
    fn a_mistyped_address_is_refused() {
        let mut text = OnionAddress::from_bytes([7; 32]).to_string();
        text.replace_range(0..1, if text.starts_with('a') { "b" } else { "a" });
        assert!(
            text.parse::<OnionAddress>().is_err(),
            "checksum must catch {text}"
        );
    }
}
