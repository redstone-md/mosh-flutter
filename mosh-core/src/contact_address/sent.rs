//! The requests this installation sent, the ones it withdrew and the chats
//! they became. They stay on this installation: linked devices never
//! exchange them.
use super::book::{decode, encode};
use super::link::ContactLink;
use super::records::{OutgoingRequest, Withdrawal};
use crate::persistence::{Persistence, PersistenceError};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) const OUTGOING: &str = "out:";
pub(super) const CHAT: &str = "chat:";
pub(super) const WITHDRAWN: &str = "withdrawn:";

/// Sent requests by address key, and the chats earlier ones became.
pub(crate) struct Sent {
    store: Arc<Persistence>,
    outgoing: BTreeMap<String, OutgoingRequest>,
    /// Withdrawals owed to the owner, by request id: the opener may ask
    /// again and withdraw again before an owner device is back.
    withdrawn: BTreeMap<String, Withdrawal>,
    /// Chats that came from an address, by address key, so opening the
    /// address again returns the chat.
    chats: BTreeMap<String, String>,
}

impl Sent {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            outgoing: BTreeMap::new(),
            withdrawn: BTreeMap::new(),
            chats: BTreeMap::new(),
        }
    }

    /// Takes a sent request or chat row; rows of other kinds are left. A
    /// request whose link this version no longer reads names an address it
    /// cannot reach, so its row is deleted.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<(), PersistenceError> {
        if let Some(address) = key.strip_prefix(OUTGOING) {
            let request: OutgoingRequest = decode(row)?;
            if !readable(&request) {
                return self.store.delete_contact_address_row(key);
            }
            self.outgoing.insert(address.to_string(), request);
        } else if let Some(address) = key.strip_prefix(CHAT) {
            self.chats.insert(address.to_string(), decode(row)?);
        } else if let Some(id) = key.strip_prefix(WITHDRAWN) {
            let withdrawal: Withdrawal = decode(row)?;
            if !readable(&withdrawal.request) {
                return self.store.delete_contact_address_row(key);
            }
            self.withdrawn.insert(id.to_string(), withdrawal);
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

    /// The requests withdrawn from `address_key` whose withdrawal is still
    /// owed.
    pub fn withdrawals_to<'a>(
        &'a self,
        address_key: &'a [u8; 32],
    ) -> impl Iterator<Item = &'a OutgoingRequest> {
        self.withdrawn_requests()
            .filter(|request| request.address().address_key == *address_key)
    }

    /// The address keys with a request or an owed withdrawal to send.
    pub fn addresses(&self) -> BTreeSet<[u8; 32]> {
        self.outgoing()
            .chain(self.withdrawn_requests())
            .map(|request| request.address().address_key)
            .collect()
    }

    /// The outgoing request whose replies come on `channel`.
    pub fn outgoing_on(&self, channel: &str) -> Option<&OutgoingRequest> {
        self.outgoing()
            .find(|request| request.reply_channel() == channel)
    }

    /// The withdrawn request whose replies come on `channel`.
    pub fn withdrawal_on(&self, channel: &str) -> Option<&OutgoingRequest> {
        self.withdrawn_requests()
            .find(|request| request.reply_channel() == channel)
    }

    fn withdrawn_requests(&self) -> impl Iterator<Item = &OutgoingRequest> {
        self.withdrawn
            .values()
            .map(|withdrawal| &withdrawal.request)
    }

    pub fn save_outgoing(&mut self, request: OutgoingRequest) -> Result<(), PersistenceError> {
        let address = hex::encode(request.address().address_key);
        self.store
            .put_contact_address_row(&format!("{OUTGOING}{address}"), &encode(&request)?)?;
        self.outgoing.insert(address, request);
        Ok(())
    }

    pub fn withdrawals(&self) -> impl Iterator<Item = &Withdrawal> {
        self.withdrawn.values()
    }

    /// Replaces an outgoing request with its withdrawal, which is repeated
    /// to the owner from now on.
    pub fn withdraw(&mut self, request: OutgoingRequest, now: u64) -> Result<(), PersistenceError> {
        let address = hex::encode(request.address().address_key);
        let id = hex::encode(request.intro.request_id);
        let withdrawal = Withdrawal::new(request, now);
        self.store.replace_contact_address_row(
            &format!("{OUTGOING}{address}"),
            &format!("{WITHDRAWN}{id}"),
            &encode(&withdrawal)?,
        )?;
        self.outgoing.remove(&address);
        self.withdrawn.insert(id, withdrawal);
        Ok(())
    }

    /// Drops a withdrawal an owner device acknowledged or that expired.
    pub fn remove_withdrawal(&mut self, request_id: &[u8; 16]) -> Result<(), PersistenceError> {
        let id = hex::encode(request_id);
        self.store
            .delete_contact_address_row(&format!("{WITHDRAWN}{id}"))?;
        self.withdrawn.remove(&id);
        Ok(())
    }

    /// Drops the outgoing request to `address_key` whose chat exists here.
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

/// Whether `request`'s link still reads: [`OutgoingRequest::address`]
/// assumes it does.
fn readable(request: &OutgoingRequest) -> bool {
    ContactLink::parse(&request.link).is_ok()
}
