//! The account's contact address and the message requests it receives
//! (ADR 0056). This module owns the link codec, the key derivations and the
//! `contact_address` table; it never calls into the DM or device-link owners.
mod book;
mod keys;
mod link;

use flutter_rust_bridge::frb;
pub(crate) use keys::is_contact_channel;

/// Why a contact address action failed.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContactAddressError {
    /// This build's Moss has no anonymous rooms; one-time invitations still
    /// work.
    Unavailable,
    /// The link is damaged, forged or not a contact link.
    InvalidLink,
    /// The link is this account's own address.
    OwnAddress,
    /// The request does not exist (any more).
    MissingRequest,
    Failed(String),
}

impl std::fmt::Display for ContactAddressError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => write!(formatter, "contact address unavailable"),
            Self::InvalidLink => write!(formatter, "invalid contact link"),
            Self::OwnAddress => write!(formatter, "this is your own contact address"),
            Self::MissingRequest => write!(formatter, "message request is missing"),
            Self::Failed(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for ContactAddressError {}

impl From<crate::persistence::PersistenceError> for ContactAddressError {
    fn from(error: crate::persistence::PersistenceError) -> Self {
        Self::Failed(error.to_string())
    }
}
