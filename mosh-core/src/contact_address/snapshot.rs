//! What the UI sees of a message request.
use super::frames::RequestText;
use super::records::{IncomingRequest, OutgoingRequest};
use flutter_rust_bridge::frb;
use serde::Serialize;

/// Where a request stands (ADR 0056, "Request states").
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactRequestStatus {
    /// Received, waiting for the owner's decision.
    Pending,
    /// Accepted; the opener has not joined the chat yet.
    Accepting,
    /// Sent; no owner device has acknowledged it yet.
    Sending,
    /// Some owner device stored it.
    Delivered,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContactRequestMessage {
    pub message_id: String,
    pub body: String,
    pub sent_at_ms: u64,
    pub own: bool,
}

/// A message request in the personal chat list: `incoming` on the owner's
/// side, outgoing on the opener's. `name` is the other side's name.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContactRequestSnapshot {
    pub request_id: String,
    pub incoming: bool,
    pub name: String,
    pub status: ContactRequestStatus,
    pub messages: Vec<ContactRequestMessage>,
    pub created_ms: u64,
    /// The chat an accepted request becomes: on the owner's side once it
    /// accepts, on the opener's once it joins.
    pub chat_session_id: Option<String>,
    /// On the opener's side of a request from a scanned QR: the code the
    /// owner compares with its own screen before it trusts the chat.
    pub meeting_code: Option<String>,
}

/// What opening a contact link led to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactOpened {
    /// A new or the existing request to this address.
    Request(ContactRequestSnapshot),
    /// The chat an earlier request to this address became.
    Chat(String),
}

fn messages(texts: &[RequestText], own: bool) -> Vec<ContactRequestMessage> {
    texts
        .iter()
        .map(|text| ContactRequestMessage {
            message_id: text.message_id.clone(),
            body: text.body.clone(),
            sent_at_ms: text.sent_at_ms,
            own,
        })
        .collect()
}

impl IncomingRequest {
    pub(crate) fn snapshot(&self) -> ContactRequestSnapshot {
        ContactRequestSnapshot {
            request_id: hex::encode(self.intro.request_id),
            incoming: true,
            name: self.intro.name.clone(),
            status: match self.accepted {
                Some(_) => ContactRequestStatus::Accepting,
                None => ContactRequestStatus::Pending,
            },
            messages: messages(&self.texts, false),
            created_ms: self.received_ms,
            chat_session_id: self
                .accepted
                .as_ref()
                .map(|accepted| accepted.session_id.clone()),
            meeting_code: None,
        }
    }
}

impl OutgoingRequest {
    pub(crate) fn snapshot(&self) -> ContactRequestSnapshot {
        ContactRequestSnapshot {
            request_id: hex::encode(self.intro.request_id),
            incoming: false,
            name: self.address().name,
            status: match self.acked.is_empty() {
                true => ContactRequestStatus::Sending,
                false => ContactRequestStatus::Delivered,
            },
            messages: messages(&self.texts, true),
            created_ms: self.created_ms,
            chat_session_id: self.chat.clone(),
            meeting_code: self
                .intro
                .met
                .zip(self.meeting_nonce)
                .map(|(secret, nonce)| {
                    super::meeting::code(
                        &secret,
                        &nonce,
                        &self.intro.request_id,
                        &self.intro.request_key,
                    )
                }),
        }
    }
}
