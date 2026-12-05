//! The owner's side: host the route, store and acknowledge requests, and
//! turn an accepted request into a chat.
use super::*;
use crate::contact_address::{
    seal_owner, Accepted, AddressKeys, IncomingRequest, OwnerFrame, RequestIntro,
};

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

    /// Accept: mint an invitation only the opener's Moss id can use and send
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

    /// Hosts the current route and every retired one that still has
    /// undecided requests, and leaves the rest.
    pub(super) fn keep_hosting(&mut self, now: u64) {
        if self.contact.unavailable || now < self.contact.host_retry_ms {
            return;
        }
        if let Err(error) = self.host_routes() {
            self.contact.host_retry_ms = now + HOST_RETRY_MS;
            dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                "contact address",
                &format!("could not host: {error}"),
            );
        }
    }

    fn host_routes(&mut self) -> Result<(), ContactAddressError> {
        let (installation, wanted) = self.wanted_routes()?;
        let stale: Vec<(String, String)> = self
            .contact
            .hosted
            .iter()
            .filter(|(room, _)| !wanted.contains_key(*room))
            .map(|(room, channel)| (room.clone(), channel.clone()))
            .collect();
        let fresh: Vec<AddressKeys> = wanted
            .into_iter()
            .filter(|(room, _)| !self.contact.hosted.contains_key(room))
            .map(|(_, keys)| keys)
            .collect();
        if stale.is_empty() && fresh.is_empty() {
            return Ok(());
        }
        let rooms = self
            .transport
            .contact_routes()
            .ok_or(ContactAddressError::Unavailable)?;
        for (room, channel) in stale {
            rooms.leave(&room, &[channel]);
            self.contact.hosted.remove(&room);
        }
        for keys in fresh {
            let route = keys.route();
            let hosted = rooms.host(
                &route.room(),
                &keys.host_of(&installation).to_bytes(),
                &[route.request_channel()],
            );
            if hosted == Err(ContactAddressError::Unavailable) {
                self.contact.unavailable = true;
            }
            hosted?;
            self.contact
                .hosted
                .insert(route.room(), route.request_channel());
        }
        Ok(())
    }

    /// This installation and the generations it hosts, by route room.
    fn wanted_routes(
        &mut self,
    ) -> Result<(String, BTreeMap<String, AddressKeys>), ContactAddressError> {
        let mut book = self.contact_book()?;
        let wanted: BTreeMap<String, AddressKeys> = book
            .hosted_generations()?
            .into_iter()
            .map(|keys| (keys.route().room(), keys))
            .collect();
        let installation = book.installation().to_string();
        if installation.is_empty() && !wanted.is_empty() {
            return Err(failed("this installation has no account yet"));
        }
        Ok((installation, wanted))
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

    /// Sends the invitation of an accepted request (again), unless a
    /// withdrawal cancelled its Accept and the service step has yet to drop
    /// it.
    pub(super) fn answer(&self, request: &IncomingRequest, now: u64) {
        let Some(book) = self.contact.opened() else {
            return;
        };
        let (Some(accepted), Some(keys)) = (
            request
                .accepted
                .as_ref()
                .filter(|accepted| !book.cancelled(accepted, now)),
            book.address.keyring().keys_for(&request.address),
        ) else {
            return;
        };
        drop(book);
        self.reply(
            &keys,
            &request.intro,
            OwnerFrame::Invite {
                request_id: request.intro.request_id,
                invite_uri: accepted.invite_uri.clone(),
            },
        );
    }

    /// Sends `frame` on the reply channel of the request `intro` opened.
    pub(super) fn reply(&self, keys: &AddressKeys, intro: &RequestIntro, frame: OwnerFrame) {
        let route = keys.route();
        let sent = seal_owner(&frame, keys, &intro.reply_key).and_then(|bytes| {
            match self.transport.publish(
                &route.room(),
                &route.reply_channel(&intro.request_id),
                &bytes,
            ) {
                Ok(()) | Err(PublishError::NoPeers(_)) => Ok(()),
                Err(PublishError::Other(error)) => Err(error),
            }
        });
        if let Err(error) = sent {
            dlog::write(
                LogLevel::Warn,
                kinds::FRAME,
                "contact address",
                &format!("could not answer: {error}"),
            );
        }
    }

    /// An accepted request retires once its opener is admitted: the chat
    /// takes its texts, and later copies of its frames are ignored.
    pub(super) fn finish_admitted_requests(&mut self) {
        let admitted: Vec<IncomingRequest> = match self.contact.opened() {
            Some(book) => book
                .requests
                .incoming()
                .filter(|request| {
                    request.accepted.as_ref().is_some_and(|accepted| {
                        self.sessions
                            .get(&accepted.session_id)
                            .is_some_and(|session| session.peer_joined)
                    })
                })
                .cloned()
                .collect(),
            None => return,
        };
        for request in admitted {
            let session_id = &request.accepted.as_ref().expect("filtered").session_id;
            if let Some(session) = self.sessions.get_mut(session_id) {
                super::import_texts(session, &request.texts, &request.intro.name, false);
            }
            self.contact.inviting.remove(&request.intro.request_id);
            if let Ok(mut book) = self.contact_book() {
                let _ = book
                    .requests
                    .retire_incoming(&request.intro.request_id, session_id);
            }
        }
    }
}
