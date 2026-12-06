//! Who someone is, apart from where their node is (ADR 0057).
//!
//! An account id names one installation's account: the public half of the key
//! that signs its invitations, KeyPackages and org envelopes, and the identity
//! its MLS credentials carry. It is not a network address. Reaching an account
//! is the DM transport's job, which resolves it to a node in one place.
//!
//! Until the node id starts rotating (MOSH-178) the account key is also the
//! Moss node key, so the two ids hold the same hex string. Code must not rely
//! on that: anything that dials, streams or reads the mesh goes through the
//! transport.

use std::fmt;

use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// The durable "who" of a DM counterpart, a linked device, an org member or
/// a group sender. Serialized as the bare string, so wire fields keep their
/// format.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(String);

impl AccountId {
    /// Wraps an id read from a frame, a record or the bridge. It is a claim
    /// until a signature or an MLS credential proves it.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The account whose key this is: its public half, hex-encoded.
    pub fn of_key(key: &VerifyingKey) -> Self {
        Self(hex::encode(key.to_bytes()))
    }

    /// The account that signs with `key`.
    pub fn of_signer(key: &SigningKey) -> Self {
        Self::of_key(&key.verifying_key())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl From<&str> for AccountId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

impl From<String> for AccountId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

/// A signed frame names its author as a plain string; comparing that claim
/// with a verified account needs no conversion.
macro_rules! compares_with_text {
    ($($text:ty),*) => {$(
        impl PartialEq<$text> for AccountId {
            fn eq(&self, other: &$text) -> bool {
                self.0 == *other
            }
        }
        impl PartialEq<AccountId> for $text {
            fn eq(&self, other: &AccountId) -> bool {
                *self == other.0
            }
        }
    )*};
}
compares_with_text!(str, &str, String);

impl fmt::Display for AccountId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Debug for AccountId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "AccountId({})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_named_by_its_public_key_in_hex() {
        let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]).verifying_key();
        let account = AccountId::of_key(&key);
        assert_eq!(account.as_str().len(), 64);
        assert_eq!(hex::decode(account.as_str()).unwrap(), key.to_bytes());
    }

    #[test]
    fn an_account_id_is_the_bare_string_on_the_wire() {
        let account = AccountId::new("ab".repeat(32));
        let json = serde_json::to_string(&account).unwrap();
        assert_eq!(json, format!("\"{}\"", "ab".repeat(32)));
        assert_eq!(serde_json::from_str::<AccountId>(&json).unwrap(), account);
    }
}
