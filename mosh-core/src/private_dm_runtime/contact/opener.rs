//! The opener's side: open a link and send the request and its texts until
//! an owner device acknowledges them. Joining the chat it offers is in
//! `joining`.
use super::*;
use crate::contact_address::{
    admits_text, open_owner, proof_context, proof_payload, reply_key_pair, seal_opener,
    truncate_name, ContactLink, ContactOpened, OpenerFrame, OutgoingRequest, OwnerFrame,
    RequestIntro, FRAME_BYTES_MAX,
};
use crate::private_dm_runtime::transport::AnonymousRooms;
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
            if book.address.keyring().owns(&address.address_key) {
                return Err(ContactAddressError::OwnAddress);
            }
            let outgoing = book.sent.outgoing_to(&address.address_key).cloned();
            let chat = book
                .sent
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
        self.contact_book()?.sent.save_outgoing(request.clone())?;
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
            .sent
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
        let sealed = seal(&request, &frame).map_err(failed)?;
        if !admits_text(&request.texts, &text) || sealed.len() > FRAME_BYTES_MAX {
            return Err(ContactAddressError::TextLimit);
        }
        request.texts.push(text);
        self.contact_book()?.sent.save_outgoing(request.clone())?;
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
            .sent
            .outgoing()
            .find(|request| request.intro.request_id == *id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        let address = request.address();
        self.contact_book()?
            .sent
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
        let mut intro = RequestIntro {
            request_id,
            opener,
            name,
            reply_key,
            request_key,
            proof: Vec::new(),
        };
        intro.proof = prove(rooms, address, &intro)?;
        Ok(OutgoingRequest {
            link: link.to_string(),
            intro,
            reply_private,
            request_seed,
            texts: Vec::new(),
            acked: Default::default(),
            created_ms: now_ms(),
            chat: None,
            owner_wakes: Default::default(),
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
            Some(book) => book.sent.outgoing().cloned().collect(),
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
            .sent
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
                    // An owner device is online: its phones need no wake.
                    request.owner_wakes = Default::default();
                    self.contact_book()
                        .map_err(|error| error.to_string())?
                        .sent
                        .save_outgoing(request)
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            }
            OwnerFrame::Invite { .. } if self.joined_chat(&request).is_some() => Ok(()),
            OwnerFrame::Invite { invite_uri, .. } => self.join_offered_chat(request, &invite_uri),
        }
    }
}

/// This installation's signature over `intro` for `address`, so the owner
/// learns a Moss id the opener holds.
fn prove(
    rooms: &dyn AnonymousRooms,
    address: &ContactLink,
    intro: &RequestIntro,
) -> Result<Vec<u8>, ContactAddressError> {
    let payload = proof_payload(
        &address.address_key,
        &intro.request_id,
        &intro.reply_key,
        &intro.request_key,
        &intro.name,
    );
    let room = address.route().room();
    let signed = rooms
        .sign_as_installation(&proof_context(&room), &payload)
        .map_err(failed)?;
    Ok(signed.sig)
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
pub(super) fn route_channels(request: &OutgoingRequest) -> Vec<String> {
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
