//! Request records of the `contact_address` table (ADR 0056, "Request
//! states"): the owner's incoming requests and the opener's outgoing ones.
use super::book::{decode, encode};
use super::frames::{RequestIntro, RequestText};
use super::link::ContactLink;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A request this account received: `pending` until Accept, `accepting`
/// once the invitation is minted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IncomingRequest {
    pub intro: RequestIntro,
    pub texts: Vec<RequestText>,
    pub received_ms: u64,
    pub accepted: Option<Accepted>,
    /// The address (hex of its key) the request came through; its replies
    /// are signed with that generation's keys, on that generation's route.
    #[serde(default)]
    pub address: String,
}

/// The invitation Accept minted for a request. A linked device that learns
/// of the Accept keeps the minting device's invitation and mints none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Accepted {
    pub session_id: String,
    pub invite_uri: String,
    /// The requests that held this Accept: the one the owner accepted,
    /// then each newer request of its opener that took it over. A
    /// withdrawal or Delete of any of them cancels it. Empty on Accepts
    /// saved before it was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held_by: Vec<[u8; 16]>,
}

/// The most requests an Accept records as its holders; later ones are not
/// recorded, so a record stays well inside a sync page.
const HOLDERS_MAX: usize = 16;

impl Accepted {
    /// This Accept as `newer` takes it over from `older`.
    pub fn taken_over(mut self, older: [u8; 16], newer: [u8; 16]) -> Self {
        for id in [older, newer] {
            if !self.held_by.contains(&id) && self.held_by.len() < HOLDERS_MAX {
                self.held_by.push(id);
            }
        }
        self
    }
}

/// A request this installation sent through someone's address.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OutgoingRequest {
    pub link: String,
    pub intro: RequestIntro,
    pub reply_private: Vec<u8>,
    pub request_seed: [u8; 32],
    pub texts: Vec<RequestText>,
    /// Frame ids some owner device acknowledged.
    pub acked: BTreeSet<String>,
    pub created_ms: u64,
    /// The chat the owner's invitation was joined into. The request stays
    /// until a read of the requests has shown it, so the app can open it.
    #[serde(default)]
    pub chat: Option<String>,
    /// When the owner's phones may be woken again while no owner device
    /// acknowledged, kept so a rejoin or restart goes on where it was; an
    /// acknowledgement starts it afresh.
    #[serde(default)]
    pub owner_wakes: OwnerWakes,
    /// The link was scanned from the owner's screen in person, so the chat
    /// it becomes starts trusted with the direct path (ADR 0058).
    #[serde(default)]
    pub in_person: bool,
    /// What the owner's QR device drew for this request's meeting code,
    /// from its acknowledgement; the code is shown once it is known.
    #[serde(default)]
    pub meeting_nonce: Option<[u8; 16]>,
    /// The join of `chat` while it waits for its Welcome: a chat is only
    /// saved by its first Welcome, so after a restart the join goes on from
    /// here with the same KeyPackage. Gone once the chat is saved.
    #[serde(default)]
    pub join: Option<SavedJoin>,
}

/// What a join that still waits for its Welcome goes on from after a
/// restart: the invitation and the MLS material its KeyPackage came from.
/// Kept only in the encrypted store, never sent to a linked device.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedJoin {
    pub invite_uri: String,
    pub signer_public: Vec<u8>,
    pub recovery: crate::org_runtime::PendingJoinRecovery,
}

impl std::fmt::Debug for SavedJoin {
    /// Never the key material.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SavedJoin")
    }
}

/// When something repeated until the other side answers is due next: at
/// once, then after `FIRST_MS`, doubling to `MAX_MS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Backoff<const FIRST_MS: u64, const MAX_MS: u64> {
    next_ms: u64,
    gap_ms: u64,
}

impl<const FIRST_MS: u64, const MAX_MS: u64> Default for Backoff<FIRST_MS, MAX_MS> {
    fn default() -> Self {
        Self {
            next_ms: 0,
            gap_ms: FIRST_MS,
        }
    }
}

impl<const FIRST_MS: u64, const MAX_MS: u64> Backoff<FIRST_MS, MAX_MS> {
    /// Whether to go now; if so, the next time is scheduled.
    pub fn due(&mut self, now: u64) -> bool {
        if now < self.next_ms {
            return false;
        }
        self.next_ms = now + self.gap_ms;
        self.gap_ms = (self.gap_ms * 2).min(MAX_MS);
        true
    }
}

/// The owner's phones are woken from 2 minutes apart, as often as the wake
/// service lets a request handle be woken, doubling to an hour.
pub(crate) type OwnerWakes = Backoff<{ 2 * 60_000 }, { 60 * 60_000 }>;

impl OutgoingRequest {
    /// Whether the saved link still reads: a link of a retired format does
    /// not, and [`Self::address`] assumes it does.
    pub fn readable(&self) -> bool {
        ContactLink::parse(&self.link).is_ok()
    }

    pub fn address(&self) -> ContactLink {
        ContactLink::parse(&self.link).expect("saved links were verified")
    }

    /// The channel the owner's replies to this request come on.
    pub fn reply_channel(&self) -> String {
        self.address().route().reply_channel(&self.intro.request_id)
    }
}

/// A request the opener withdrew, kept without its texts until an owner
/// device acknowledges the withdrawal or a tombstone would have expired.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Withdrawal {
    pub request: OutgoingRequest,
    pub withdrawn_ms: u64,
}

impl Withdrawal {
    pub fn new(request: OutgoingRequest, now: u64) -> Self {
        Self {
            request: OutgoingRequest {
                texts: Vec::new(),
                acked: BTreeSet::new(),
                join: None,
                ..request
            },
            withdrawn_ms: now,
        }
    }

    /// Whether to stop repeating: the owner's tombstone of the request, had
    /// a withdrawal sent at once reached it, would have expired by now.
    pub fn expired(&self, now: u64) -> bool {
        now >= self.withdrawn_ms + super::decisions::TOMBSTONE_MS
    }
}

/// The account's incoming requests and the chats they became. Linked
/// devices share them.
pub(crate) struct Requests {
    store: Arc<Persistence>,
    incoming: BTreeMap<String, IncomingRequest>,
    /// Chats that incoming requests became, by request id, so a late copy
    /// of a request frame does not bring the request back.
    admitted: BTreeMap<String, String>,
}

const INCOMING: &str = "in:";
const ADMITTED: &str = "admitted:";

impl Requests {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            incoming: BTreeMap::new(),
            admitted: BTreeMap::new(),
        }
    }

    /// Drops the account's requests from memory, keeping this
    /// installation's own; the rows are gone already.
    pub fn clear_account(&mut self) {
        self.incoming.clear();
        self.admitted.clear();
    }

    /// Whether requests came through `address`.
    pub fn has_requests(&self, address: &str) -> bool {
        self.incoming
            .values()
            .any(|request| request.address == address)
    }

    /// The chats incoming requests became, by request id.
    pub(super) fn admitted_chats(&self) -> impl Iterator<Item = (&String, &String)> {
        self.admitted.iter()
    }

    /// Takes a request row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(id) = key.strip_prefix(INCOMING) {
            self.incoming.insert(id.to_string(), decode(row)?);
        } else if let Some(id) = key.strip_prefix(ADMITTED) {
            self.admitted.insert(id.to_string(), decode(row)?);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    pub fn incoming(&self) -> impl Iterator<Item = &IncomingRequest> {
        self.incoming.values()
    }

    pub fn incoming_request(&self, request_id: &[u8; 16]) -> Option<&IncomingRequest> {
        self.incoming.get(&hex::encode(request_id))
    }

    /// Saves a request with its texts in send order, the order every
    /// linked device keeps them in. Its first save alerts an owner whose
    /// Mosh is off screen (MOSH-168).
    pub fn save_incoming(&mut self, mut request: IncomingRequest) -> Result<(), PersistenceError> {
        request
            .texts
            .sort_by(|a, b| (a.sent_at_ms, &a.message_id).cmp(&(b.sent_at_ms, &b.message_id)));
        let id = hex::encode(request.intro.request_id);
        self.store.put_incoming_contact_request(
            &format!("{INCOMING}{id}"),
            &id,
            &encode(&request)?,
            request.accepted.is_none(),
        )?;
        self.incoming.insert(id, request);
        Ok(())
    }

    pub fn remove_incoming(&mut self, request_id: &[u8; 16]) -> Result<(), PersistenceError> {
        let id = hex::encode(request_id);
        self.store
            .delete_contact_address_row(&format!("{INCOMING}{id}"))?;
        self.incoming.remove(&id);
        Ok(())
    }

    /// Retires an incoming request into the chat it became.
    pub fn retire_incoming(
        &mut self,
        request_id: &[u8; 16],
        session_id: &str,
    ) -> Result<(), PersistenceError> {
        self.record_admitted(request_id, session_id)?;
        self.remove_incoming(request_id)
    }

    /// Records that a request became `session_id`, here or on a linked
    /// device. Its record, if any, stays until the DM runtime settles it.
    pub(super) fn record_admitted(
        &mut self,
        request_id: &[u8; 16],
        session_id: &str,
    ) -> Result<(), PersistenceError> {
        let id = hex::encode(request_id);
        self.store
            .put_contact_address_row(&format!("{ADMITTED}{id}"), &encode(&session_id)?)?;
        self.admitted.insert(id, session_id.to_string());
        Ok(())
    }

    /// Whether this request already became a chat.
    pub fn admitted(&self, request_id: &[u8; 16]) -> bool {
        self.admitted_as(request_id).is_some()
    }

    /// The chat this request became, on whichever device admitted it.
    pub fn admitted_as(&self, request_id: &[u8; 16]) -> Option<&str> {
        self.admitted
            .get(&hex::encode(request_id))
            .map(String::as_str)
    }

    /// Records the invitation Accept minted, unless a linked device accepted
    /// the request first. Returns the invitation the request keeps, or
    /// `None` once the request is gone. Decisions are checked by
    /// [`super::AddressBook::record_accept`], which the runtime calls.
    pub fn record_accept(
        &mut self,
        request_id: &[u8; 16],
        minted: Accepted,
    ) -> Result<Option<Accepted>, PersistenceError> {
        let Some(mut request) = self.incoming_request(request_id).cloned() else {
            return Ok(None);
        };
        if let Some(accepted) = &request.accepted {
            return Ok(Some(accepted.clone()));
        }
        request.accepted = Some(minted.clone());
        self.save_incoming(request)?;
        Ok(Some(minted))
    }
}
