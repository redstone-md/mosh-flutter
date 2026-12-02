//! The account's contact address and the message requests it receives
//! (ADR 0056). This module owns the link codec, the key derivations and the
//! `contact_address` table; it never calls into the DM or device-link owners.
mod book;
mod decisions;
mod frames;
mod generations;
mod keys;
mod link;
mod records;
mod shared;
mod siblings;
pub mod snapshot;
mod sync;

pub(crate) use book::AddressBook;
pub(crate) use frames::{
    open_opener, open_owner, proof_context, proof_payload, seal_opener, seal_owner, verify_opener,
    OpenerFrame, OwnerFrame, RequestIntro, RequestText,
};
pub(crate) use keys::{reply_key_pair, AddressKeys};
pub(crate) use link::{truncate_name, ContactLink};
pub(crate) use records::{Accepted, IncomingRequest, OutgoingRequest};
pub(crate) use shared::{lock, shared_book, SharedBook};
pub use snapshot::{
    ContactOpened, ContactRequestMessage, ContactRequestSnapshot, ContactRequestStatus,
};
pub(crate) use sync::SyncPage;

pub(crate) use keys::is_contact_channel;

/// Why a contact address action failed.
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
    /// A linked device may already hold the account's address; it is being
    /// fetched before a new one would be created.
    Syncing,
}

impl std::fmt::Display for ContactAddressError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => write!(formatter, "contact address unavailable"),
            Self::InvalidLink => write!(formatter, "invalid contact link"),
            Self::OwnAddress => write!(formatter, "this is your own contact address"),
            Self::MissingRequest => write!(formatter, "message request is missing"),
            Self::Failed(message) => write!(formatter, "{message}"),
            Self::Syncing => write!(formatter, "contact address is syncing from linked devices"),
        }
    }
}

impl std::error::Error for ContactAddressError {}

impl From<crate::persistence::PersistenceError> for ContactAddressError {
    fn from(error: crate::persistence::PersistenceError) -> Self {
        Self::Failed(error.to_string())
    }
}
