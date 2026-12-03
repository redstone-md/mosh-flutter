//! The requests this installation sent and the chats they became. They stay
//! on this installation: linked devices never exchange them.
use super::book::{decode, encode};
use super::records::OutgoingRequest;
use crate::persistence::{Persistence, PersistenceError};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) const OUTGOING: &str = "out:";
pub(super) const CHAT: &str = "chat:";

/// Sent requests by address key, and the chats earlier ones became.
pub(crate) struct Sent {
    store: Arc<Persistence>,
    outgoing: BTreeMap<String, OutgoingRequest>,
    /// Chats that came from an address, by address key, so opening the
    /// address again returns the chat.
    chats: BTreeMap<String, String>,
}

impl Sent {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            outgoing: BTreeMap::new(),
            chats: BTreeMap::new(),
        }
    }

    /// Takes a sent request or chat row; rows of other kinds are left.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<(), PersistenceError> {
        if let Some(address) = key.strip_prefix(OUTGOING) {
            self.outgoing.insert(address.to_string(), decode(row)?);
        } else if let Some(address) = key.strip_prefix(CHAT) {
            self.chats.insert(address.to_string(), decode(row)?);
        }
        Ok(())
    }

    pub fn outgoing(&self) -> impl Iterator<Item = &OutgoingRequest> {
        self.outgoing.values()
    }

    /// The outgoing requests no owner device has acknowledged yet.
    pub fn unacknowledged(&self) -> impl Iterator<Item = &OutgoingRequest> {
        self.outgoing
            .values()
            .filter(|request| request.acked.is_empty() && request.chat.is_none())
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
