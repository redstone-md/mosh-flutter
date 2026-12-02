//! The owner's side: host the route, store and acknowledge requests, and
//! turn an accepted request into a chat.
use super::*;
use crate::contact_address::{
    open_opener, seal_owner, verify_opener, Accepted, AddressKeys, IncomingRequest, OpenerFrame,
    OwnerFrame,
};

impl PrivateDmRuntime {
    /// This account's contact link, created the first time it is shown.
    /// Showing it also starts hosting its route. A linked device first
    /// waits a few seconds for its siblings' copy (`Syncing`).
    pub fn contact_address(&mut self, name: &str) -> Result<String, ContactAddressError> {
        if self.transport.anonymous_rooms().is_none() {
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

    /// Replaces the address with a new one under the same name and hosts it
    /// at once. The old route stays only while its requests wait for a
    /// decision. A hosting failure after the switch is retried by the
    /// service step, so the new link is returned either way.
    pub fn reset_contact_address(&mut self) -> Result<String, ContactAddressError> {
        if self.transport.anonymous_rooms().is_none() {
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
                .incoming_request(&id)
                .cloned()
                .ok_or(ContactAddressError::MissingRequest)?;
            (request, book.name().unwrap_or_default().to_string())
        };
        if request.accepted.is_none() {
            let minted = self.mint_invitation(&request, owner)?;
            // The book was free while minting: a linked device may have
            // accepted or decided the request meanwhile.
            let kept = self.contact_book()?.record_accept(&id, minted.clone())?;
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
        match self.authenticated_owned_invite(&invite.invite_uri, &request.intro.opener) {
            Ok(invite_uri) => Ok(Accepted {
                session_id: invite.session_id,
                invite_uri,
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
            book.incoming().any(|request| {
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
        let wanted: BTreeMap<String, AddressKeys> = self
            .contact_book()?
            .hosted_generations()?
            .into_iter()
            .map(|keys| (keys.route().room(), keys))
            .collect();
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
            .anonymous_rooms()
            .ok_or(ContactAddressError::Unavailable)?;
        for (room, channel) in stale {
            rooms.leave(&room, &[channel]);
            self.contact.hosted.remove(&room);
        }
        for keys in fresh {
            let route = keys.route();
            let hosted = rooms.host(
                &route.room(),
                &keys.host.to_bytes(),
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

    /// An opener frame on the request channel of one address generation. A
    /// retired generation answers only the requests it already holds.
    pub(super) fn receive_opener_frame(
        &mut self,
        channel: &str,
        payload: &[u8],
        now: u64,
    ) -> Result<(), String> {
        let mut book = self.contact_book().map_err(|error| error.to_string())?;
        let (address, keys) = book
            .generation_on(channel)
            .ok_or("no contact address on this route")?;
        let (frame, signed) = open_opener(&keys, payload)?;
        // Admitted, deleted and blocked requests stay closed, however often
        // the opener repeats them: it re-sends its request after a restart.
        let id = frame.request_id();
        if book.admitted(&id) || book.deleted(&id, now) {
            return Ok(());
        }
        let Some(mut request) = request_for(&book, &address, &frame, now)? else {
            return Ok(());
        };
        verify_opener(
            &frame,
            signed,
            &request.intro.request_key,
            &keys.address_public(),
        )?;
        if let OpenerFrame::Text { text, .. } = &frame {
            if !request
                .texts
                .iter()
                .any(|t| t.message_id == text.message_id)
            {
                request.texts.push(text.clone());
            }
        }
        book.save_incoming(request.clone())
            .map_err(|error| error.to_string())?;
        drop(book);
        self.reply(
            &keys,
            &request,
            OwnerFrame::Ack {
                request_id: request.intro.request_id,
                frame_id: frame.frame_id().to_string(),
            },
        );
        self.answer(&request);
        Ok(())
    }

    /// Repeats the invitation of every accepted request until its opener is
    /// admitted: the opener has no other way to learn of the Accept, and an
    /// invitation published while it was offline is lost.
    pub(super) fn repeat_invitations(&mut self, now: u64) {
        let accepted: Vec<IncomingRequest> = match self.contact.opened() {
            Some(book) => book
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
                self.answer(&request);
            }
        }
    }

    /// Sends the invitation of an accepted request (again).
    fn answer(&self, request: &IncomingRequest) {
        let (Some(accepted), Some(keys)) = (
            request.accepted.as_ref(),
            self.contact
                .opened()
                .and_then(|book| book.keys_for(&request.address)),
        ) else {
            return;
        };
        self.reply(
            &keys,
            request,
            OwnerFrame::Invite {
                request_id: request.intro.request_id,
                invite_uri: accepted.invite_uri.clone(),
            },
        );
    }

    fn reply(&self, keys: &AddressKeys, request: &IncomingRequest, frame: OwnerFrame) {
        let route = keys.route();
        let sent = seal_owner(&frame, keys, &request.intro.reply_key).and_then(|bytes| match self
            .transport
            .publish(
                &route.room(),
                &route.reply_channel(&request.intro.request_id),
                &bytes,
            ) {
            Ok(()) | Err(PublishError::NoPeers(_)) => Ok(()),
            Err(PublishError::Other(error)) => Err(error),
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
                let _ = book.retire_incoming(&request.intro.request_id, session_id);
            }
        }
    }
}

/// The record an opener frame belongs to, or `None` for a new request on a
/// reset address: its opener sees what it would for an offline owner, no
/// acknowledgement.
fn request_for(
    book: &AddressBook,
    address: &str,
    frame: &OpenerFrame,
    now: u64,
) -> Result<Option<IncomingRequest>, String> {
    match (book.incoming_request(&frame.request_id()), frame) {
        (Some(known), _) if book.settled(known, now) => Ok(None),
        (Some(known), _) if known.address == address => Ok(Some(known.clone())),
        (Some(_), _) => Err("request of another address generation".into()),
        (None, OpenerFrame::Request(_)) if book.current_address().as_deref() != Some(address) => {
            Ok(None)
        }
        (None, OpenerFrame::Request(intro)) if book.blocks(&intro.opener) => Ok(None),
        (None, OpenerFrame::Request(intro)) => Ok(Some(IncomingRequest {
            intro: intro.clone(),
            texts: Vec::new(),
            received_ms: now,
            accepted: None,
            address: address.to_string(),
        })),
        (None, OpenerFrame::Text { .. }) => Err("text before its request".into()),
    }
}
