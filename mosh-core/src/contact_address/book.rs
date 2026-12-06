//! The `contact_address` table of one installation: the address, the
//! requests in both directions and the owner's decisions, each a part that
//! owns its rows.
use super::address::Address;
use super::choices::Choices;
use super::decisions::Decisions;
use super::keys::AddressKeys;
use super::records::{Accepted, IncomingRequest, Requests};
use super::sent::Sent;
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
    pub sent: Sent,
    pub decisions: Decisions,
    pub choices: Choices,
    pub(super) siblings: Siblings,
}

impl AddressBook {
    pub fn open(store: Arc<Persistence>) -> Result<Self, PersistenceError> {
        let mut book = Self {
            address: Address::new(store.clone()),
            requests: Requests::new(store.clone()),
            sent: Sent::new(store.clone()),
            decisions: Decisions::new(store.clone()),
            choices: Choices::new(store.clone()),
            siblings: Default::default(),
            store: store.clone(),
        };
        for (key, row) in store.contact_address_rows()? {
            if !book.address.load(&key, &row)?
                && !book.decisions.load(&key, &row)?
                && !book.choices.load(&key, &row)?
                && !book.requests.load(&key, &row)?
            {
                book.sent.load(&key, &row)?;
            }
        }
        Ok(book)
    }

    /// This installation's account id, whose key hosts the address here.
    pub fn installation(&self) -> &str {
        self.siblings.installation()
    }

    /// The link to show for `name`; the address is created on its first
    /// show, for the account this installation belongs to.
    pub fn show(&mut self, name: &str) -> Result<String, ContactAddressError> {
        self.address.show(name, self.siblings.account())
    }

    /// Whether the account has an address yet; asking creates none.
    pub fn exists(&self) -> bool {
        self.address.name().is_some()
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

    /// Whether `accepted` no longer holds: a request that held it was
    /// withdrawn or deleted, possibly after a newer request of its opener
    /// took it over. A withdrawal always cancels an Accept.
    pub fn cancelled(&self, accepted: &Accepted, now: u64) -> bool {
        accepted
            .held_by
            .iter()
            .any(|id| self.decisions.cancels_accept(id, now))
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
    /// left out. A cancelled Accept is not taken.
    pub(crate) fn merge_incoming(
        &mut self,
        mut remote: IncomingRequest,
        now: u64,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        if self.settled(&remote, now) {
            return Ok(None);
        }
        if remote
            .accepted
            .as_ref()
            .is_some_and(|accepted| self.cancelled(accepted, now))
        {
            remote.accepted = None;
        }
        self.requests.merge(remote)
    }

    /// Stores what an opener frame brought, as [`Self::merge_incoming`]
    /// does. A new request is taken only on the current address: the book
    /// was free while the frame was read, and a linked device's reset may
    /// have retired its address meanwhile.
    pub(crate) fn merge_received(
        &mut self,
        remote: IncomingRequest,
        now: u64,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        let new = self
            .requests
            .incoming_request(&remote.intro.request_id)
            .is_none();
        if new && self.address.current().as_deref() != Some(remote.address.as_str()) {
            return Ok(None);
        }
        self.merge_incoming(remote, now)
    }

    /// Records the invitation Accept minted, unless some device decided the
    /// request meanwhile or a linked device accepted it first. Returns the
    /// invitation the request keeps, or `None` once it is decided or gone.
    pub fn record_accept(
        &mut self,
        request_id: &[u8; 16],
        minted: Accepted,
        now: u64,
    ) -> Result<Option<Accepted>, PersistenceError> {
        match self.requests.incoming_request(request_id) {
            Some(request) if !self.settled(request, now) => {
                self.requests.record_accept(request_id, minted)
            }
            _ => Ok(None),
        }
    }

    /// Undecided requests a newer one of the same opener supersedes, each
    /// with the id of the newest.
    pub fn superseded(&self, now: u64) -> Vec<(IncomingRequest, [u8; 16])> {
        super::limits::superseded(self.undecided(now))
    }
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
