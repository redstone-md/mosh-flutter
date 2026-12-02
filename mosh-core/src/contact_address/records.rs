//! Request records of the `contact_address` table (ADR 0056, "Request
//! states"): the owner's incoming requests and the opener's outgoing ones.
use super::book::{decode, encode, AddressBook};
use super::frames::{RequestIntro, RequestText};
use super::link::ContactLink;
use crate::persistence::PersistenceError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A request this account received: `pending` until Accept, `accepting`
/// once the invitation is minted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct IncomingRequest {
    pub intro: RequestIntro,
    pub texts: Vec<RequestText>,
    pub received_ms: u64,
    pub accepted: Option<Accepted>,
    /// The address generation the request came through; its replies are
    /// signed with that generation's keys, on that generation's route.
    #[serde(default)]
    pub generation: u64,
}

/// The invitation Accept minted for a request.
#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// The request rows, loaded with the address state.
#[derive(Default)]
pub(super) struct Requests {
    pub incoming: BTreeMap<String, IncomingRequest>,
    pub outgoing: BTreeMap<String, OutgoingRequest>,
    /// Chats that came from an address, by address key, so opening the
    /// address again returns the chat.
    pub chats: BTreeMap<String, String>,
    /// Chats that incoming requests became, by request id, so a late copy
    /// of a request frame does not bring the request back.
    pub admitted: BTreeMap<String, String>,
}

const INCOMING: &str = "in:";
const OUTGOING: &str = "out:";
const CHAT: &str = "chat:";
const ADMITTED: &str = "admitted:";

impl Requests {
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
}

impl AddressBook {
    pub fn incoming(&self) -> impl Iterator<Item = &IncomingRequest> {
        self.requests.incoming.values()
    }

    pub fn incoming_request(&self, request_id: &[u8; 16]) -> Option<&IncomingRequest> {
        self.requests.incoming.get(&hex::encode(request_id))
    }

    pub fn save_incoming(&mut self, request: IncomingRequest) -> Result<(), PersistenceError> {
        let id = hex::encode(request.intro.request_id);
        self.store
            .put_contact_address_row(&format!("{INCOMING}{id}"), &encode(&request)?)?;
        self.requests.incoming.insert(id, request);
        Ok(())
    }

    pub fn remove_incoming(&mut self, request_id: &[u8; 16]) -> Result<(), PersistenceError> {
        let id = hex::encode(request_id);
        self.store
            .delete_contact_address_row(&format!("{INCOMING}{id}"))?;
        self.requests.incoming.remove(&id);
        Ok(())
    }

    /// Retires an incoming request into the chat it became.
    pub fn retire_incoming(
        &mut self,
        request_id: &[u8; 16],
        session_id: &str,
    ) -> Result<(), PersistenceError> {
        let id = hex::encode(request_id);
        self.store
            .put_contact_address_row(&format!("{ADMITTED}{id}"), &encode(&session_id)?)?;
        self.requests.admitted.insert(id, session_id.to_string());
        self.remove_incoming(request_id)
    }

    /// Whether this request already became a chat.
    pub fn admitted(&self, request_id: &[u8; 16]) -> bool {
        self.requests
            .admitted
            .contains_key(&hex::encode(request_id))
    }

    pub fn outgoing(&self) -> impl Iterator<Item = &OutgoingRequest> {
        self.requests.outgoing.values()
    }

    pub fn outgoing_to(&self, address_key: &[u8; 32]) -> Option<&OutgoingRequest> {
        self.requests.outgoing.get(&hex::encode(address_key))
    }

    pub fn save_outgoing(&mut self, request: OutgoingRequest) -> Result<(), PersistenceError> {
        let address = hex::encode(request.address().address_key);
        self.store
            .put_contact_address_row(&format!("{OUTGOING}{address}"), &encode(&request)?)?;
        self.requests.outgoing.insert(address, request);
        Ok(())
    }

    /// Drops an outgoing request the opener withdrew.
    pub fn remove_outgoing(&mut self, address_key: &[u8; 32]) -> Result<(), PersistenceError> {
        let address = hex::encode(address_key);
        self.store
            .delete_contact_address_row(&format!("{OUTGOING}{address}"))?;
        self.requests.outgoing.remove(&address);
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
        self.requests.outgoing.remove(&address);
        self.requests.chats.insert(address, session_id.to_string());
        Ok(())
    }

    pub fn chat_with(&self, address_key: &[u8; 32]) -> Option<&str> {
        self.requests
            .chats
            .get(&hex::encode(address_key))
            .map(String::as_str)
    }
}
