//! The `contact_address` table of one installation: the address, the
//! requests and the owner's decisions, each a part that owns its rows.
use super::address::Address;
use super::decisions::Decisions;
use super::keys::AddressKeys;
use super::limits::admits_text;
use super::records::{IncomingRequest, Requests};
use super::siblings::Siblings;
use super::ContactAddressError;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One installation's view of the table. The parts are read and changed
/// directly; the book itself holds what involves more than one of them.
pub(crate) struct AddressBook {
    pub(super) store: Arc<Persistence>,
    pub address: Address,
    pub requests: Requests,
    pub decisions: Decisions,
    pub(super) siblings: Siblings,
}

impl AddressBook {
    pub fn open(store: Arc<Persistence>) -> Result<Self, PersistenceError> {
        let mut book = Self {
            address: Address::new(store.clone()),
            requests: Requests::new(store.clone()),
            decisions: Decisions::new(store.clone()),
            siblings: Default::default(),
            store: store.clone(),
        };
        for (key, row) in store.contact_address_rows()? {
            if !book.address.load(&key, &row)? && !book.decisions.load(&key, &row)? {
                book.requests.load(&key, &row)?;
            }
        }
        Ok(book)
    }

    /// The link to show for `name`; the address is created on its first
    /// show, for the account this installation belongs to.
    pub fn show(&mut self, name: &str) -> Result<String, ContactAddressError> {
        self.address.show(name, self.siblings.account())
    }

    /// Replaces the address with a new one under the same name and returns
    /// its link. The old one stays retired while its requests wait.
    pub fn reset(&mut self) -> Result<String, ContactAddressError> {
        let requests = &self.requests;
        self.address.reset(|address| requests.has_requests(address))
    }

    /// The generations to host: the current one and every retired one with
    /// undecided requests. Retired ones without requests are forgotten here,
    /// however their last request was decided.
    pub fn hosted_generations(&mut self) -> Result<Vec<AddressKeys>, PersistenceError> {
        let requests = &self.requests;
        self.address
            .hosted(|address| requests.has_requests(address))
    }

    /// Whether a request was decided on some device: it became a chat, was
    /// deleted or its opener blocked. The DM runtime removes it.
    pub fn settled(&self, request: &IncomingRequest, now: u64) -> bool {
        let id = &request.intro.request_id;
        self.requests.admitted(id)
            || self.decisions.deleted(id, now)
            || self.decisions.blocks(&request.intro.opener)
    }

    /// The incoming requests still waiting for a decision. A request that
    /// was decided elsewhere stays in the book until the DM runtime settles
    /// it, but is not offered again.
    pub fn undecided(&self, now: u64) -> impl Iterator<Item = &IncomingRequest> {
        self.requests
            .incoming()
            .filter(move |request| !self.settled(request, now))
    }

    /// Stores `remote`, a request or part of its texts from a linked device
    /// or the opener, and returns the stored record. Texts are united by id
    /// and the invitation this device minted stays. The intake limits hold
    /// here too, so a sibling cannot store past them: `None` for a decided
    /// request or a new one without room, and a text past the limits is
    /// left out.
    pub(crate) fn merge_incoming(
        &mut self,
        remote: IncomingRequest,
        now: u64,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        if self.settled(&remote, now) {
            return Ok(None);
        }
        let local = match self.requests.incoming_request(&remote.intro.request_id) {
            Some(local) => local.clone(),
            None if self.requests.has_room_for(&remote.intro, &remote.address) => IncomingRequest {
                texts: Vec::new(),
                ..remote.clone()
            },
            None => return Ok(None),
        };
        let merged = unite(local, remote);
        if self.requests.incoming_request(&merged.intro.request_id) != Some(&merged) {
            self.requests.save_incoming(merged.clone())?;
        }
        Ok(Some(merged))
    }

    /// Undecided requests a newer one of the same opener supersedes, each
    /// with the id of the newest.
    pub fn superseded(&self, now: u64) -> Vec<(IncomingRequest, [u8; 16])> {
        super::limits::superseded(self.undecided(now))
    }
}

/// `local` with `remote`'s texts it lacks, as far as the limits admit, the
/// earlier receive time and either side's Accept.
fn unite(local: IncomingRequest, remote: IncomingRequest) -> IncomingRequest {
    let mut merged = local;
    for text in remote.texts {
        let held = merged.texts.iter().any(|t| t.message_id == text.message_id);
        if !held && admits_text(&merged.texts, &text) {
            merged.texts.push(text);
        }
    }
    merged.received_ms = merged.received_ms.min(remote.received_ms);
    merged.accepted = merged.accepted.or(remote.accepted);
    merged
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
