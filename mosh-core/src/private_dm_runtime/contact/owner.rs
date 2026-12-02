//! The owner's side: host the route, store and acknowledge requests, and
//! turn an accepted request into a chat.
use super::*;
use crate::contact_address::{
    open_opener, seal_owner, verify_opener, Accepted, AddressKeys, IncomingRequest, OpenerFrame,
    OwnerFrame,
};

impl PrivateDmRuntime {
    /// This account's contact link, created the first time it is shown.
    /// Showing it also starts hosting its route.
    pub fn contact_address(&mut self, name: &str) -> Result<String, ContactAddressError> {
        if self.transport.anonymous_rooms().is_none() {
            return Err(ContactAddressError::Unavailable);
        }
        let link = self.contact_book()?.show(name)?;
        self.contact.unavailable = false;
        self.host_route()?;
        Ok(link)
    }

    /// Accept: mint an invitation only the opener's Moss id can use and send
    /// it on the request's reply channel. Accepting again resends it.
    pub fn accept_contact_request(
        &mut self,
        request_id: &str,
    ) -> Result<ContactRequestSnapshot, ContactAddressError> {
        self.drain_inbound();
        let id = super::request_id(request_id)?;
        let book = self.contact_book()?;
        let mut request = book
            .incoming_request(&id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        let owner = book.name().unwrap_or_default().to_string();
        if request.accepted.is_none() {
            request.accepted = Some(self.mint_invitation(&request, owner)?);
            self.contact_book()?.save_incoming(request.clone())?;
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
        self.contact.book.as_ref().is_some_and(|book| {
            book.incoming().any(|request| {
                request
                    .accepted
                    .as_ref()
                    .is_some_and(|accepted| accepted.session_id == session_id)
            })
        })
    }

    pub(super) fn keep_hosting(&mut self, now: u64) {
        let has_address = self.contact_book().is_ok_and(|book| book.keys().is_some());
        if !has_address
            || self.contact.unavailable
            || self.contact.hosted.is_some()
            || now < self.contact.host_retry_ms
        {
            return;
        }
        if let Err(error) = self.host_route() {
            self.contact.host_retry_ms = now + HOST_RETRY_MS;
            dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                "contact address",
                &format!("could not host: {error}"),
            );
        }
    }

    fn host_route(&mut self) -> Result<(), ContactAddressError> {
        let Some(keys) = self.contact_book()?.keys() else {
            return Ok(());
        };
        let route = keys.route();
        if self.contact.hosted.as_deref() == Some(route.room().as_str()) {
            return Ok(());
        }
        let rooms = self
            .transport
            .anonymous_rooms()
            .ok_or(ContactAddressError::Unavailable)?;
        let hosted = rooms.host(
            &route.room(),
            &keys.host.to_bytes(),
            &[route.request_channel()],
        );
        if hosted == Err(ContactAddressError::Unavailable) {
            self.contact.unavailable = true;
        }
        hosted?;
        self.contact.hosted = Some(route.room());
        Ok(())
    }

    pub(super) fn receive_opener_frame(&mut self, payload: &[u8], now: u64) -> Result<(), String> {
        let book = self.contact_book().map_err(|error| error.to_string())?;
        let keys = book.keys().ok_or("no contact address")?;
        let (frame, signed) = open_opener(&keys, payload)?;
        // Admitted, deleted and blocked requests stay closed, however often
        // the opener repeats them: it re-sends its request after a restart.
        let id = frame.request_id();
        if book.admitted(&id) || book.deleted(&id, now) {
            return Ok(());
        }
        let known = book.incoming_request(&frame.request_id()).cloned();
        let mut request = match (known, &frame) {
            (Some(known), _) => known,
            (None, OpenerFrame::Request(intro)) if book.blocks(&intro.opener) => return Ok(()),
            (None, OpenerFrame::Request(intro)) => IncomingRequest {
                intro: intro.clone(),
                texts: Vec::new(),
                received_ms: now,
                accepted: None,
            },
            (None, OpenerFrame::Text { .. }) => return Err("text before its request".into()),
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
        let Some(book) = self.contact.book.as_ref() else {
            return;
        };
        let accepted: Vec<IncomingRequest> = book
            .incoming()
            .filter(|request| request.accepted.is_some())
            .cloned()
            .collect();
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
            self.contact.book.as_ref().and_then(AddressBook::keys),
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
        let Some(book) = self.contact.book.as_ref() else {
            return;
        };
        let admitted: Vec<IncomingRequest> = book
            .incoming()
            .filter(|request| {
                request.accepted.as_ref().is_some_and(|accepted| {
                    self.sessions
                        .get(&accepted.session_id)
                        .is_some_and(|session| session.peer_joined)
                })
            })
            .cloned()
            .collect();
        for request in admitted {
            let session_id = &request.accepted.as_ref().expect("filtered").session_id;
            if let Some(session) = self.sessions.get_mut(session_id) {
                super::import_texts(session, &request.texts, &request.intro.name, false);
            }
            self.contact.inviting.remove(&request.intro.request_id);
            if let Ok(book) = self.contact_book() {
                let _ = book.retire_incoming(&request.intro.request_id, session_id);
            }
        }
    }
}
