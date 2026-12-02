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
}

impl OutgoingRequest {
    pub fn address(&self) -> ContactLink {
        ContactLink::parse(&self.link).expect("saved links were verified")
    }
}

/// The request store: requests in both directions and the chats they
/// became.
pub(crate) struct Requests {
    store: Arc<Persistence>,
    incoming: BTreeMap<String, IncomingRequest>,
    outgoing: BTreeMap<String, OutgoingRequest>,
    /// Chats that came from an address, by address key, so opening the
    /// address again returns the chat.
    chats: BTreeMap<String, String>,
    /// Chats that incoming requests became, by request id, so a late copy
    /// of a request frame does not bring the request back.
    admitted: BTreeMap<String, String>,
}

const INCOMING: &str = "in:";
const OUTGOING: &str = "out:";
const CHAT: &str = "chat:";
const ADMITTED: &str = "admitted:";

impl Requests {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            incoming: BTreeMap::new(),
            outgoing: BTreeMap::new(),
            chats: BTreeMap::new(),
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

    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<(), PersistenceError> {
        if let Some(id) = key.strip_prefix(INCOMING) {
            self.incoming.insert(id.to_string(), decode(row)?);
        } else if let Some(address) = key.strip_prefix(OUTGOING) {
            self.outgoing.insert(address.to_string(), decode(row)?);
        } else if let Some(address) = key.strip_prefix(CHAT) {
            self.chats.insert(address.to_string(), decode(row)?);
        } else if let Some(id) = key.strip_prefix(ADMITTED) {
            self.admitted.insert(id.to_string(), decode(row)?);
        }
        Ok(())
    }

    pub fn incoming(&self) -> impl Iterator<Item = &IncomingRequest> {
        self.incoming.values()
    }

    pub fn incoming_request(&self, request_id: &[u8; 16]) -> Option<&IncomingRequest> {
        self.incoming.get(&hex::encode(request_id))
    }

    /// Saves a request with its texts in send order, the order every
    /// linked device keeps them in.
    pub fn save_incoming(&mut self, mut request: IncomingRequest) -> Result<(), PersistenceError> {
        request
            .texts
            .sort_by(|a, b| (a.sent_at_ms, &a.message_id).cmp(&(b.sent_at_ms, &b.message_id)));
        let id = hex::encode(request.intro.request_id);
        self.store
            .put_contact_address_row(&format!("{INCOMING}{id}"), &encode(&request)?)?;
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

    /// Records the invitation Accept minted, unless a linked device decided
    /// the request meanwhile or accepted it first. Returns the invitation
    /// the request keeps, or `None` once the request is gone.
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

    pub fn outgoing(&self) -> impl Iterator<Item = &OutgoingRequest> {
        self.outgoing.values()
    }

    pub fn outgoing_to(&self, address_key: &[u8; 32]) -> Option<&OutgoingRequest> {
        self.outgoing.get(&hex::encode(address_key))
    }

    pub fn save_outgoing(&mut self, request: OutgoingRequest) -> Result<(), PersistenceError> {
        let address = hex::encode(request.address().address_key);
        self.store
            .put_contact_address_row(&format!("{OUTGOING}{address}"), &encode(&request)?)?;
        self.outgoing.insert(address, request);
        Ok(())
    }

    /// Drops an outgoing request the opener withdrew.
    pub fn remove_outgoing(&mut self, address_key: &[u8; 32]) -> Result<(), PersistenceError> {
        let address = hex::encode(address_key);
        self.store
            .delete_contact_address_row(&format!("{OUTGOING}{address}"))?;
        self.outgoing.remove(&address);
        Ok(())
    }

    /// Retires an outgoing request into the chat it became.
    pub fn retire_outgoing(
        &mut self,
        address_key: &[u8; 32],
        session_id: &str,
    ) -> Result<(), PersistenceError> {
        let address = hex::encode(address_key);
        self.store
            .put_contact_address_row(&format!("{CHAT}{address}"), &encode(&session_id)?)?;
        self.store
            .delete_contact_address_row(&format!("{OUTGOING}{address}"))?;
        self.outgoing.remove(&address);
        self.chats.insert(address, session_id.to_string());
        Ok(())
    }

    pub fn chat_with(&self, address_key: &[u8; 32]) -> Option<&str> {
        self.chats
            .get(&hex::encode(address_key))
            .map(String::as_str)
    }
}
