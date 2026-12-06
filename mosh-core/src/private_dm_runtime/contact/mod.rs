//! Message requests through a contact address, inside the DM runtime
//! (ADR 0056). The address module owns the records; this runtime hosts the
//! route, answers and repeats frames in its service step, and on Accept
//! turns a request into an ordinary DM.
mod choices;
mod decisions;
mod hosting;
mod intake;
mod joining;
mod meeting;
mod opener;
mod opener_withdrawal;
mod owner;
mod owner_replies;
mod owner_withdrawal;
mod replace;
mod request_wake;
mod route;

use super::*;
use crate::contact_address::{
    is_contact_channel, AddressBook, Backoff, ContactAddressError, ContactRequestSnapshot,
    RequestBucket, RequestText, SharedBook,
};
use std::collections::BTreeMap;
use std::sync::MutexGuard;

/// How long the owner waits before hosting again after a failure that may
/// pass (a node that is still starting).
const HOST_RETRY_MS: u64 = 5_000;

const REPEAT_FIRST_MS: u64 = 2_000;
const REPEAT_MAX_MS: u64 = 60_000;

/// When a frame that has not had its effect yet is sent again: at once,
/// then after 2 s, doubling to 60 s. Neither side can tell a lost frame from
/// a slow one, so each repeats until the other side's answer arrives.
pub(super) type Repeats = Backoff<REPEAT_FIRST_MS, REPEAT_MAX_MS>;

/// An outgoing request's stay on its route since this installation joined
/// it. Until an owner device answers, the request frame is repeated even
/// when it was acknowledged before: an owner that accepted meanwhile has no
/// other way to learn the opener is back, and answers it with the
/// invitation.
#[derive(Default)]
pub(super) struct Guest {
    repeats: Repeats,
    answered: bool,
    /// The owner's phones are not woken before this, so an owner device
    /// that is online answers first; set at the first step after a join.
    wakes_from: Option<u64>,
    /// The reply channels this installation listens on there.
    channels: Vec<String>,
}

/// The contact address state a running DM runtime keeps beside the table.
#[derive(Default)]
pub(super) struct ContactDesk {
    /// The installation's address book, shared with its device-link
    /// runtime.
    book: Option<SharedBook>,
    /// The route rooms this installation hosts, with their request channels.
    hosted: BTreeMap<String, String>,
    /// No contact routes on this transport; nothing is retried.
    unavailable: bool,
    host_retry_ms: u64,
    /// Routes this installation joined for its outgoing requests and
    /// withdrawals, by address key.
    joined: BTreeMap<String, Guest>,
    /// Accepted requests whose invitation is repeated until the opener is
    /// admitted, by request id.
    inviting: BTreeMap<[u8; 16], Repeats>,
    /// New requests this device may still store.
    bucket: RequestBucket,
    /// Opener frames opened in the current service step.
    frames_opened_this_step: usize,
    /// Request wakes for Dart to send.
    request_wakes: Vec<crate::conversation::wake::Wake>,
    /// The secrets this device's screen showed in a QR.
    meetings: crate::contact_address::Meetings,
    /// Requests whose meeting the user confirmed, by request id, until
    /// their chat is trusted.
    met: std::collections::BTreeSet<[u8; 16]>,
}

impl ContactDesk {
    /// The table, opened on first use.
    fn book(
        &mut self,
        store: Option<&Arc<Persistence>>,
    ) -> Result<MutexGuard<'_, AddressBook>, ContactAddressError> {
        if self.book.is_none() {
            let store = store.ok_or_else(|| {
                ContactAddressError::Failed("contact address needs the history store".into())
            })?;
            self.book = Some(crate::contact_address::shared_book(store)?);
        }
        Ok(crate::contact_address::lock(
            self.book.as_ref().expect("opened above"),
        ))
    }

    /// The table, if it was opened.
    fn opened(&self) -> Option<MutexGuard<'_, AddressBook>> {
        self.book.as_ref().map(crate::contact_address::lock)
    }
}

impl PrivateDmRuntime {
    /// Whether the account has a contact address, without creating one.
    pub fn has_contact_address(&mut self) -> Result<bool, ContactAddressError> {
        Ok(self.contact_book()?.exists())
    }

    /// The book, told which installation this is: the address's onion
    /// service here is keyed for it.
    fn contact_book(&mut self) -> Result<MutexGuard<'_, AddressBook>, ContactAddressError> {
        let store = self.sessions.persistence().cloned();
        let installation = self.transport.local_account();
        let mut book = self.contact.book(store.as_ref())?;
        if let Some(installation) = installation {
            book.bind_installation(installation.as_str());
        }
        Ok(book)
    }

    /// Requests waiting for a decision and requests this installation sent.
    /// A read changes nothing: the service step takes frames in and settles
    /// requests. A sent request that became a chat names it in every read
    /// until the app dismisses it.
    pub fn list_contact_requests(
        &mut self,
    ) -> Result<Vec<ContactRequestSnapshot>, ContactAddressError> {
        let mut requests: Vec<ContactRequestSnapshot> = {
            let book = self.contact_book()?;
            book.undecided(now_ms())
                .map(|request| request.snapshot())
                .chain(book.sent.outgoing().map(|request| request.snapshot()))
                .collect()
        };
        // A chat a restart lost before its first Welcome is asked for again
        // by the next service step; it is not named meanwhile.
        for request in requests.iter_mut().filter(|request| !request.incoming) {
            if !request
                .chat_session_id
                .as_ref()
                .is_some_and(|chat| self.sessions.holds(chat))
            {
                request.chat_session_id = None;
            }
        }
        Ok(requests)
    }

    /// A contact frame from the inbox: opener frames on the request
    /// channel, owner replies on a reply channel.
    pub(super) fn route_contact_frame(&mut self, message: &MossReceivedMessage, now: u64) {
        debug_assert!(is_contact_channel(&message.channel));
        let routed = if message.channel.ends_with("-req") {
            self.receive_opener_frame(&message.channel, &message.payload, now)
        } else {
            self.receive_owner_frame(&message.channel, &message.payload)
        };
        if let Err(error) = routed {
            dlog::write(
                LogLevel::Warn,
                kinds::FRAME,
                "contact address",
                &format!("dropping frame: {error}"),
            );
        }
    }

    /// The contact part of a tick: host the route, repeat what the other
    /// side has not answered, finish requests whose chat was admitted and
    /// apply what linked devices decided, trust included.
    pub(super) fn pump_contacts(&mut self, now: u64) {
        if self.sessions.persistence().is_none() {
            return;
        }
        self.keep_hosting(now);
        self.wake_owners(now);
        self.repeat_outgoing(now);
        self.repeat_invitations(now);
        self.finish_admitted_requests();
        self.settle_contact_requests(now);
        self.trust_met_chats(now);
        self.follow_trust_choices();
    }
}

/// Adds the texts written before Accept to the new chat with their ids,
/// authors and times.
fn import_texts(session: &mut PrivateDmSession, texts: &[RequestText], author: &str, own: bool) {
    for text in texts {
        let message = session.messages.stamp(ChatMessage {
            metadata: Some(crate::message_deletion::MessageMetadata {
                is_own: Some(own),
                ..Default::default()
            }),
            from_device: author.to_string(),
            body: text.body.clone(),
            message_id: Some(text.message_id.clone()),
            sent_at_ms: Some(text.sent_at_ms),
            attachment: None,
            call_event: None,
            delivery_status: own.then_some(MessageDeliveryStatus::Delivered),
            delivery_error: None,
            retryable: None,
            retry_count: None,
            read: None,
        });
        if !session.messages.holds_copy_of(&message) {
            session.messages.push(message);
        }
    }
}

fn failed(error: impl std::fmt::Display) -> ContactAddressError {
    ContactAddressError::Failed(error.to_string())
}

fn request_id(hex_id: &str) -> Result<[u8; 16], ContactAddressError> {
    hex::decode(hex_id)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(ContactAddressError::MissingRequest)
}

#[cfg(test)]
mod background_tests;
#[cfg(test)]
mod decision_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tor_tests;

#[cfg(test)]
mod delivery_tests;

#[cfg(test)]
mod joining_tests;
#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod meeting_tests;
#[cfg(test)]
mod pending_limit_tests;
#[cfg(test)]
mod replace_tests;

#[cfg(test)]
mod guest_tests;
#[cfg(test)]
mod linked_tests;
#[cfg(test)]
mod request_wake_tests;
#[cfg(test)]
mod withdrawal_order_tests;
#[cfg(test)]
mod withdrawal_tests;
