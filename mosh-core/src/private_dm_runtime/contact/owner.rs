//! The owner's side: host the route, store and acknowledge requests, and
//! turn an accepted request into a chat.
use super::*;
use crate::contact_address::{Accepted, IncomingRequest};

impl PrivateDmRuntime {
    /// This account's contact link, created the first time it is shown.
    /// Showing it also starts hosting its route. A linked device first
    /// waits a few seconds for its siblings' copy (`Syncing`).
    pub fn ensure_contact_address(&mut self, name: &str) -> Result<String, ContactAddressError> {
        if self.transport.contact_routes().is_none() {
            return Err(ContactAddressError::Unavailable);
        }
        let link = {
            let mut book = self.contact_book()?;
            if book.awaits_siblings(now_ms()) {
                return Err(ContactAddressError::Syncing);
            }
            book.show(name)?
        };
        self.contact.unavailable = false;
        self.host_routes()?;
        Ok(link)
    }

    /// The text of the QR this device shows: the contact link and a fresh
    /// one-time secret, so whoever's camera reads it is met in person
    /// (`contact_address/meeting.rs`). Copying the link never carries one.
    pub fn contact_address_qr(&mut self, name: &str) -> Result<String, ContactAddressError> {
        let link = self.ensure_contact_address(name)?;
        let secret = self.contact.meetings.issue(now_ms());
        Ok(crate::contact_address::meeting_qr(&link, &secret))
    }

    /// Replaces the address with a new one under the same name and hosts it
    /// at once. The old route stays only while its requests wait for a
    /// decision. A hosting failure after the switch is retried by the
    /// service step, so the new link is returned either way.
    pub fn reset_contact_address(&mut self) -> Result<String, ContactAddressError> {
        if self.transport.contact_routes().is_none() {
            return Err(ContactAddressError::Unavailable);
        }
        let link = self.contact_book()?.reset()?;
        self.contact.host_retry_ms = 0;
        self.keep_hosting(now_ms());
        Ok(link)
    }

    /// Accept: mint an invitation only the opener's account can use and send
    /// it on the request's reply channel. Accepting again resends it, and a
    /// request a linked device accepted keeps that device's invitation.
    pub fn accept_contact_request(
        &mut self,
        request_id: &str,
    ) -> Result<ContactRequestSnapshot, ContactAddressError> {
        self.drain_inbound();
        self.settle_contact_requests(now_ms());
        let id = super::request_id(request_id)?;
        let (mut request, owner) = {
            let book = self.contact_book()?;
            let request = book
                .requests
                .incoming_request(&id)
                .filter(|request| !book.settled(request, now_ms()))
                .cloned()
                .ok_or(ContactAddressError::MissingRequest)?;
            (request, book.address.name().unwrap_or_default().to_string())
        };
        if request.accepted.is_none() {
            let minted = self.mint_invitation(&request, owner)?;
            // The book was free while minting: a linked device may have
            // accepted or decided the request meanwhile.
            let kept = self
                .contact_book()?
                .record_accept(&id, minted.clone(), now_ms())?;
            if kept.as_ref() != Some(&minted) {
                let _ = self.delete_pending_invite(&minted.session_id);
            }
            request.accepted = Some(kept.ok_or(ContactAddressError::MissingRequest)?);
        }
        self.contact.inviting.insert(id, Repeats::default());
        self.repeat_invitations(now_ms());
        Ok(request.snapshot())
    }

    fn mint_invitation(
        &mut self,
        request: &IncomingRequest,
        owner: String,
    ) -> Result<Accepted, ContactAddressError> {
        let invite = self
            .create_invitation(
                StartSessionRequest {
                    display_name: owner,
                    listen_port: 0,
                    static_peer: None,
                },
                false,
            )
            .map_err(failed)?;
        // The request proved the opener's account, so the chat names it
        // before any handshake: its route is judged against every other
        // chat with the opener from the start (ADR 0058).
        if let Ok(session) = self.session_mut(&invite.session_id) {
            session.note_peer_account(Some(request.intro.opener.clone()));
        }
        match self.authenticated_owned_invite(&invite.invite_uri, request.intro.opener.as_str()) {
            Ok(invite_uri) => Ok(Accepted {
                session_id: invite.session_id,
                invite_uri,
                held_by: vec![request.intro.request_id],
            }),
            Err(error) => {
                let _ = self.delete_pending_invite(&invite.session_id);
                Err(failed(error))
            }
        }
    }

    /// Whether this session is the invitation Accept minted for a request,
    /// which is not one of the user's saved invitations.
    pub(in crate::private_dm_runtime) fn minted_for_request(&self, session_id: &str) -> bool {
        self.contact.opened().is_some_and(|book| {
            book.requests.incoming().any(|request| {
                request
                    .accepted
                    .as_ref()
                    .is_some_and(|accepted| accepted.session_id == session_id)
            })
        })
    }

    /// Repeats the invitation of every accepted request until its opener is
    /// admitted: the opener has no other way to learn of the Accept, and an
    /// invitation published while it was offline is lost.
    pub(super) fn repeat_invitations(&mut self, now: u64) {
        let accepted: Vec<IncomingRequest> = match self.contact.opened() {
            Some(book) => book
                .requests
                .incoming()
                .filter(|request| request.accepted.is_some())
                .cloned()
                .collect(),
            None => return,
        };
        for request in accepted {
            let repeats = self
                .contact
                .inviting
                .entry(request.intro.request_id)
                .or_default();
            if repeats.due(now) {
                self.answer(&request, now);
            }
        }
    }
}
