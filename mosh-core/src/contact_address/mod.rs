//! The account's contact address and the message requests it receives
//! (ADR 0056). This module owns the link codec, the key derivations and the
//! `contact_address` table; it never calls into the DM or device-link owners.
mod address;
mod book;
mod choices;
mod decisions;
mod frames;
mod generations;
mod keyring;
mod keys;
mod limits;
mod link;
mod meeting;
mod records;
mod sent;
mod shared;
mod siblings;
pub mod snapshot;
mod sync;
pub mod wake_rotations;

pub(crate) use book::AddressBook;
pub(crate) use frames::{
    open_opener, open_owner, proof_context, proof_payload, seal_opener, seal_owner, verify_intro,
    verify_opener, OpenerFrame, OwnerFrame, RequestIntro, RequestText, WITHDRAW_FRAME_ID,
};
pub(crate) use keys::{open as hpke_open, reply_key_pair, seal as hpke_seal, AddressKeys};
pub(crate) use limits::{admits_text, RequestBucket, FRAMES_PER_STEP, FRAME_BYTES_MAX};
pub(crate) use link::{truncate_name, ContactLink};
pub(crate) use meeting::{code as meeting_code, Meeting, MeetingSecret, Meetings, Scanner};
pub(crate) use meeting::{on_screen as meeting_qr, split as split_meeting};
pub(crate) use records::{Accepted, Backoff, IncomingRequest, OutgoingRequest, OwnerWakes};
pub(crate) use shared::{lock, shared_book, SharedBook};
pub use snapshot::{
    ContactOpened, ContactRequestMessage, ContactRequestSnapshot, ContactRequestStatus,
};
pub(crate) use sync::SyncPage;
pub use wake_rotations::WakeRotation;

pub(crate) use keys::is_contact_channel;

#[cfg(test)]
pub(crate) mod tests;

/// Why a contact address action failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContactAddressError {
    /// This transport carries no contact routes (no Tor); one-time
    /// invitations still work.
    Unavailable,
    /// The link is damaged, forged or not a contact link.
    InvalidLink,
    /// The link is this account's own address.
    OwnAddress,
    /// The request does not exist (any more).
    MissingRequest,
    Failed(String),
    /// The request already carries 10 texts, or this one is over 2,000
    /// bytes or one frame; more can be written after Accept.
    TextLimit,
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
            Self::TextLimit => write!(formatter, "message request text limit reached"),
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
