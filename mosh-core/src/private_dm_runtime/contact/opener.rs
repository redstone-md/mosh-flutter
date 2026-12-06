//! The opener's side: open a link and send the request and its texts until
//! an owner device acknowledges them. Joining the chat it offers is in
//! `joining`.
use super::*;
use crate::contact_address::{
    admits_text, open_owner, proof_context, proof_payload, reply_key_pair, seal_opener,
    split_meeting, truncate_name, ContactLink, ContactOpened, MeetingSecret, OpenerFrame,
    OutgoingRequest, OwnerFrame, RequestIntro, FRAME_BYTES_MAX,
};
use ed25519_dalek::SigningKey;

// Size exception (AGENTS.md): the opener side of a contact request, one protocol.
impl PrivateDmRuntime {
    /// Opens a contact link: the existing chat or request from this address,
    /// or a new request to it.
    pub fn open_contact_address(
        &mut self,
        link: &str,
        name: &str,
        in_person: bool,
    ) -> Result<ContactOpened, ContactAddressError> {
        let (link, met) = split_meeting(link.trim());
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
        // Only a camera that read the owner's screen hands its secret back.
        let met = met.filter(|_| in_person);
        // A request sent without the QR's secret, as from a pasted link, is
        // asked again with it once the camera read the QR. The owner takes
        // the newer request in place of the older one, so its texts go along.
        let earlier = match outgoing {
            Some(request) if met.is_none() || request.intro.met.is_some() => {
                return Ok(ContactOpened::Request(request.snapshot()));
            }
            earlier => earlier,
        };
        let mut request = self.new_request(link, &address, name, in_person, met)?;
        if let Some(earlier) = earlier {
            request.texts = earlier.texts;
        }
        self.contact_book()?.sent.save_outgoing(request.clone())?;
        self.join_route(&address)?;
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

    fn new_request(
        &self,
        link: &str,
        address: &ContactLink,
        name: &str,
        in_person: bool,
        met: Option<MeetingSecret>,
    ) -> Result<OutgoingRequest, ContactAddressError> {
        if self.transport.contact_routes().is_none() {
            return Err(ContactAddressError::Unavailable);
        }
        let opener = self
            .transport
            .local_account()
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
            met,
        };
        intro.proof = prove(self.transport.as_ref(), address, &intro)?;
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
            in_person,
            meeting_nonce: None,
        })
    }

    /// Repeats unacknowledged frames and owed withdrawals from 2 s,
    /// doubling to 60 s, and joins the routes of requests saved before a
    /// restart. After each join the request frame is repeated too until an
    /// owner device answers. A request whose chat is held has nothing left
    /// to send.
    pub(super) fn repeat_outgoing(&mut self, now: u64) {
        self.expire_withdrawals(now);
        for sending in self.routes_to_serve() {
            let address = sending[0].request().address();
            let key = hex::encode(address.address_key);
            let Some(guest) = self.contact.joined.get_mut(&key) else {
                let _ = self.join_route(&address);
                continue;
            };
            if !guest.repeats.due(now) {
                continue;
            }
            let answered = guest.answered;
            for sent in &sending {
                for frame in sent.frames(answered) {
                    self.send_frame(sent.request(), &frame);
                }
            }
        }
    }

    /// What each route carries: every withdrawal owed there, then the
    /// request to the address unless it became a chat here. Withdrawals go
    /// first, so an owner closes a withdrawn request, Accept included,
    /// before a new one of the opener could replace it: asking again after
    /// a withdrawal is always a fresh request.
    fn routes_to_serve(&mut self) -> Vec<Vec<Sending>> {
        let routes: Vec<Vec<Sending>> = match self.contact.opened() {
            Some(book) => book
                .sent
                .addresses()
                .iter()
                .map(|key| {
                    let withdrawn = book.sent.withdrawals_to(key).cloned();
                    let asking = book.sent.outgoing_to(key).cloned();
                    withdrawn
                        .map(Sending::Withdraw)
                        .chain(asking.map(Sending::Ask))
                        .collect()
                })
                .collect(),
            None => return Vec::new(),
        };
        let mut serving = Vec::new();
        for mut sending in routes {
            sending.retain(|sent| match sent {
                Sending::Ask(request) => {
                    self.joined_chat(request).is_none() && !self.forget_lost_chat(request)
                }
                Sending::Withdraw(_) => true,
            });
            if !sending.is_empty() {
                serving.push(sending);
            }
        }
        serving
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
        if let Some(taken) = self.receive_withdrawal_reply(channel, payload) {
            return taken;
        }
        let mut request = self
            .contact_book()
            .map_err(|error| error.to_string())?
            .sent
            .outgoing_on(channel)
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
            OwnerFrame::Ack { frame_id, met, .. } => {
                let nonce = met.filter(|_| request.intro.met.is_some());
                let new_nonce = nonce.is_some() && nonce != request.meeting_nonce;
                request.meeting_nonce = nonce.or(request.meeting_nonce);
                if request.acked.insert(frame_id) || new_nonce {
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
/// learns an account the opener holds.
fn prove(
    transport: &dyn DmTransport,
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
    let signed = transport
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

/// A request or a withdrawal a route carries.
enum Sending {
    Ask(OutgoingRequest),
    Withdraw(OutgoingRequest),
}

impl Sending {
    fn request(&self) -> &OutgoingRequest {
        match self {
            Self::Ask(request) | Self::Withdraw(request) => request,
        }
    }

    /// The frames to repeat: the withdrawal, or a request's unacknowledged
    /// frames and, while no owner device has `answered` since the route was
    /// joined, its request frame.
    fn frames(&self, answered: bool) -> Vec<OpenerFrame> {
        match self {
            Self::Withdraw(request) => vec![OpenerFrame::Withdraw(request.intro.clone())],
            Self::Ask(request) => unanswered(request, answered),
        }
    }
}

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
