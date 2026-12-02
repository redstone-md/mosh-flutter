//! The opener's side: open a link, send the request and its texts until an
//! owner device acknowledges them, and join the chat the owner offers.
use super::*;
use crate::contact_address::{
    admits_text, open_owner, proof_context, proof_payload, reply_key_pair, seal_opener,
    truncate_name, ContactLink, ContactOpened, OpenerFrame, OutgoingRequest, OwnerFrame,
    RequestIntro, FRAME_BYTES_MAX,
};
use ed25519_dalek::SigningKey;

impl PrivateDmRuntime {
    /// Opens a contact link: the existing chat or request from this address,
    /// or a new request to it.
    pub fn open_contact_address(
        &mut self,
        link: &str,
        name: &str,
    ) -> Result<ContactOpened, ContactAddressError> {
        let link = link.trim();
        let address = ContactLink::parse(link).map_err(|_| ContactAddressError::InvalidLink)?;
        let (outgoing, chat) = {
            let book = self.contact_book()?;
            if book.address.owns(&address.address_key) {
                return Err(ContactAddressError::OwnAddress);
            }
            let outgoing = book.requests.outgoing_to(&address.address_key).cloned();
            let chat = book
                .requests
                .chat_with(&address.address_key)
                .map(str::to_string)
                .or_else(|| outgoing.as_ref().and_then(|request| request.chat.clone()));
            (outgoing, chat)
        };
        if let Some(chat) = chat.filter(|chat| self.sessions.holds(chat)) {
            return Ok(ContactOpened::Chat(chat));
        }
        if let Some(request) = outgoing {
            return Ok(ContactOpened::Request(request.snapshot()));
        }
        let request = self.new_request(link, &address, name)?;
        self.contact_book()?
            .requests
            .save_outgoing(request.clone())?;
        self.join_route(&request)?;
        self.repeat_outgoing(now_ms());
        Ok(ContactOpened::Request(request.snapshot()))
    }

    /// Adds a text to an outgoing request and sends it. Once the request has
    /// become a chat, the text goes to that chat.
    pub fn send_contact_request_text(
        &mut self,
        request_id: &str,
        body: String,
    ) -> Result<ContactRequestSnapshot, ContactAddressError> {
        let id = super::request_id(request_id)?;
        let mut request = self
            .contact_book()?
            .requests
            .outgoing()
            .find(|request| request.intro.request_id == id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        if let Some(chat) = self.joined_chat(&request).map(str::to_string) {
            self.send_message(&chat, body).map_err(failed)?;
            return Ok(request.snapshot());
        }
        let text = RequestText {
            message_id: crate::message_id::occurrence_id("message"),
            body,
            sent_at_ms: now_ms(),
        };
        let frame = OpenerFrame::Text {
            request_id: id,
            text: text.clone(),
        };
        let fits = seal(&request, &frame).is_ok_and(|sealed| sealed.len() <= FRAME_BYTES_MAX);
        if !admits_text(&request.texts, &text) || !fits {
            return Err(ContactAddressError::TextLimit);
        }
        request.texts.push(text);
        self.contact_book()?
            .requests
            .save_outgoing(request.clone())?;
        // A new text starts the back-off again: it is sent now and
        // repeated from 2 s, not at the end of a long idle gap.
        let address = hex::encode(request.address().address_key);
        if let Some(guest) = self.contact.joined.get_mut(&address) {
            guest.repeats = Repeats::default();
        }
        self.repeat_outgoing(now_ms());
        Ok(request.snapshot())
    }

    /// Withdraws an outgoing request and leaves its route.
    pub(super) fn withdraw_outgoing(&mut self, id: &[u8; 16]) -> Result<(), ContactAddressError> {
        let request = self
            .contact_book()?
            .requests
            .outgoing()
            .find(|request| request.intro.request_id == *id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        let address = request.address();
        self.contact_book()?
            .requests
            .remove_outgoing(&address.address_key)?;
        self.contact
            .joined
            .remove(&hex::encode(address.address_key));
        if let Some(rooms) = self.transport.anonymous_rooms() {
            rooms.leave(&address.route().room(), &route_channels(&request));
        }
        Ok(())
    }

    fn new_request(
        &self,
        link: &str,
        address: &ContactLink,
        name: &str,
    ) -> Result<OutgoingRequest, ContactAddressError> {
        let rooms = self
            .transport
            .anonymous_rooms()
            .ok_or(ContactAddressError::Unavailable)?;
        let opener = self
            .transport
            .local_peer_id()
            .ok_or_else(|| failed("Moss identity unavailable"))?;
        let name = truncate_name(name.trim()).to_string();
        let request_id: [u8; 16] = rand::random();
        let (reply_private, reply_key) = reply_key_pair(&rand::random());
        let request_seed: [u8; 32] = rand::random();
        let request_key = SigningKey::from_bytes(&request_seed)
            .verifying_key()
            .to_bytes();
        let payload = proof_payload(
            &address.address_key,
            &request_id,
            &reply_key,
            &request_key,
            &name,
        );
        let room = address.route().room();
        let proof = rooms
            .sign_as_installation(&proof_context(&room), &payload)
            .map_err(failed)?
            .sig;
        Ok(OutgoingRequest {
            link: link.to_string(),
            intro: RequestIntro {
                request_id,
                opener,
                name,
                reply_key,
                request_key,
                proof,
            },
            reply_private,
            request_seed,
            texts: Vec::new(),
            acked: Default::default(),
            created_ms: now_ms(),
            chat: None,
        })
    }

    /// Joins the route as a guest; the next repeat sends every frame.
    fn join_route(&mut self, request: &OutgoingRequest) -> Result<(), ContactAddressError> {
        let address = request.address();
        let route = address.route();
        let rooms = self
            .transport
            .anonymous_rooms()
            .ok_or(ContactAddressError::Unavailable)?;
        rooms.join(&route.room(), &address.host_key, &route_channels(request))?;
        self.contact
            .joined
            .insert(hex::encode(address.address_key), Guest::default());
        Ok(())
    }

    /// Repeats unacknowledged frames from 2 s, doubling to 60 s, and joins
    /// the routes of requests saved before a restart. After each join the
    /// request frame is repeated too until an owner device answers. A
    /// request whose chat is held has nothing left to send.
    pub(super) fn repeat_outgoing(&mut self, now: u64) {
        let requests: Vec<OutgoingRequest> = match self.contact.opened() {
            Some(book) => book.requests.outgoing().cloned().collect(),
            None => return,
        };
        for request in requests {
            if self.joined_chat(&request).is_some() || self.forget_lost_chat(&request) {
                continue;
            }
            let address = hex::encode(request.address().address_key);
            let Some(guest) = self.contact.joined.get_mut(&address) else {
                let _ = self.join_route(&request);
                continue;
            };
            if !guest.repeats.due(now) {
                continue;
            }
            let answered = guest.answered;
            for frame in unanswered(&request, answered) {
                self.send_frame(&request, &frame);
            }
        }
    }

    fn send_frame(&self, request: &OutgoingRequest, frame: &OpenerFrame) {
        let route = request.address().route();
        let sent = seal(request, frame).and_then(|bytes| {
            match self
                .transport
                .publish(&route.room(), &route.request_channel(), &bytes)
            {
                Ok(()) | Err(PublishError::NoPeers(_)) => Ok(()),
                Err(PublishError::Other(error)) => Err(error),
            }
        });
        if let Err(error) = sent {
            dlog::write(
                LogLevel::Warn,
                kinds::FRAME,
                "contact request",
                &format!("could not send: {error}"),
            );
        }
    }

    pub(super) fn receive_owner_frame(
        &mut self,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), String> {
        let mut request = self
            .contact_book()
            .map_err(|error| error.to_string())?
            .requests
            .outgoing()
            .find(|request| {
                request
                    .address()
                    .route()
                    .reply_channel(&request.intro.request_id)
                    == channel
            })
            .cloned()
            .ok_or("reply for no request")?;
        let address = request.address();
        let frame = open_owner(payload, &request.reply_private, &address.address_key)?;
        if frame.request_id() != request.intro.request_id {
            return Err("reply names another request".into());
        }
        if let Some(guest) = self
            .contact
            .joined
            .get_mut(&hex::encode(address.address_key))
        {
            guest.answered = true;
        }
        match frame {
            OwnerFrame::Ack { frame_id, .. } => {
                if request.acked.insert(frame_id) {
                    self.contact_book()
                        .map_err(|error| error.to_string())?
                        .requests
                        .save_outgoing(request)
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            }
            OwnerFrame::Invite { .. } if self.joined_chat(&request).is_some() => Ok(()),
            OwnerFrame::Invite { invite_uri, .. } => self.join_offered_chat(request, &invite_uri),
        }
    }

    /// The chat `request` was joined into, while this installation holds it.
    fn joined_chat<'a>(&self, request: &'a OutgoingRequest) -> Option<&'a str> {
        request
            .chat
            .as_deref()
            .filter(|chat| self.sessions.holds(chat))
    }

    /// A join is only saved by its first Welcome, so a restart before it
    /// loses the chat. The request then asks again, and the owner, still
    /// waiting for the opener, answers with the invitation once more.
    /// Returns whether the request had a lost chat to forget.
    fn forget_lost_chat(&mut self, request: &OutgoingRequest) -> bool {
        if request.chat.is_none() {
            return false;
        }
        let mut asking = request.clone();
        asking.chat = None;
        let saved = self
            .contact_book()
            .and_then(|mut book| Ok(book.requests.save_outgoing(asking)?));
        if let Err(error) = saved {
            dlog::write(
                LogLevel::Warn,
                kinds::PERSIST,
                "contact request",
                &format!("could not forget a lost chat: {error}"),
            );
        }
        true
    }

    /// The app has opened the chat a sent request became: the request
    /// retires, and opening its link again leads to the chat. A request
    /// that is gone or has not become a chat is left as it is.
    pub fn dismiss_joined_contact_request(
        &mut self,
        request_id: &str,
    ) -> Result<(), ContactAddressError> {
        let id = super::request_id(request_id)?;
        let request = self
            .contact_book()?
            .requests
            .outgoing()
            .find(|request| request.intro.request_id == id)
            .cloned();
        let Some(request) = request else {
            return Ok(());
        };
        if let Some(chat) = self.joined_chat(&request).map(str::to_string) {
            self.contact_book()?
                .requests
                .retire_outgoing(&request.address().address_key, &chat)?;
        }
        Ok(())
    }

    /// The first valid invitation wins: join the chat, carry the texts over
    /// and leave the route. The request names the chat until it retires.
    fn join_offered_chat(
        &mut self,
        mut request: OutgoingRequest,
        invite_uri: &str,
    ) -> Result<(), String> {
        let target = super::super::invite_ownership::target_peer(invite_uri)?;
        if target.is_none() || target != self.transport.local_peer_id() {
            return Err("invitation is not for this installation".into());
        }
        let joined = self
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite_uri.to_string(),
                display_name: request.intro.name.clone(),
                listen_port: 0,
                static_peer: None,
            })
            .map_err(|error| error.to_string())?;
        if let Some(session) = self.sessions.get_mut(&joined.session_id) {
            super::import_texts(session, &request.texts, &request.intro.name, true);
        }
        let address = request.address();
        let channels = route_channels(&request);
        request.chat = Some(joined.session_id);
        self.contact_book()
            .map_err(|error| error.to_string())?
            .requests
            .save_outgoing(request)
            .map_err(|error| error.to_string())?;
        self.contact
            .joined
            .remove(&hex::encode(address.address_key));
        if let Some(rooms) = self.transport.anonymous_rooms() {
            rooms.leave(&address.route().room(), &channels);
        }
        Ok(())
    }
}

/// `frame` of `request`, sealed to its address.
fn seal(request: &OutgoingRequest, frame: &OpenerFrame) -> Result<Vec<u8>, String> {
    let address = request.address();
    let key = SigningKey::from_bytes(&request.request_seed);
    seal_opener(frame, &key, &address.address_key, &address.seal_key)
}

/// The opener only listens on its own reply channel: it publishes on the
/// request channel without subscribing, so it never receives other openers'
/// sealed frames.
fn route_channels(request: &OutgoingRequest) -> Vec<String> {
    let route = request.address().route();
    vec![route.reply_channel(&request.intro.request_id)]
}

/// The frames to repeat: every unacknowledged one, and the request frame
/// while no owner device has `answered` since the route was joined.
fn unanswered(request: &OutgoingRequest, answered: bool) -> Vec<OpenerFrame> {
    std::iter::once(OpenerFrame::Request(request.intro.clone()))
        .chain(request.texts.iter().map(|text| OpenerFrame::Text {
            request_id: request.intro.request_id,
            text: text.clone(),
        }))
        .filter(|frame| {
            let hello = !answered && matches!(frame, OpenerFrame::Request(_));
            hello || !request.acked.contains(frame.frame_id())
        })
        .collect()
}
