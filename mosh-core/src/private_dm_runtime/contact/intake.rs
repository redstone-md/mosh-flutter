//! The owner's intake of opener frames (ADR 0056, "Limits"): what is
//! opened, stored and acknowledged. A frame over a limit is dropped
//! unacknowledged and without a log line, so a flood stays quiet; the
//! opener's repeats bring it again once there is room.
use super::*;
use crate::contact_address::{
    admits_text, open_opener, verify_opener, AddressKeys, IncomingRequest, OpenerFrame, OwnerFrame,
    FRAMES_PER_STEP, FRAME_BYTES_MAX,
};

impl PrivateDmRuntime {
    /// Starts a service step: the frames it may open are counted afresh.
    pub(in crate::private_dm_runtime) fn start_contact_step(&mut self) {
        self.contact.opened = 0;
    }

    /// An opener frame on the request channel of one address generation. A
    /// retired generation answers only the requests it already holds.
    pub(super) fn receive_opener_frame(
        &mut self,
        channel: &str,
        payload: &[u8],
        now: u64,
    ) -> Result<(), String> {
        if payload.len() > FRAME_BYTES_MAX || self.contact.opened >= FRAMES_PER_STEP {
            return Ok(());
        }
        self.contact.opened += 1;
        let book = self.contact_book().map_err(|error| error.to_string())?;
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
        let new = book.incoming_request(&id).is_none();
        let request = request_for(&book, &address, &frame, now)?;
        drop(book);
        let Some(mut request) = request else {
            return Ok(());
        };
        verify_opener(
            &frame,
            signed,
            &request.intro.request_key,
            &keys.address_public(),
        )?;
        if new && !self.contact.bucket.take(now) {
            return Ok(());
        }
        if new {
            self.take_over_undecided(&mut request, now)?;
        }
        if let OpenerFrame::Text { text, .. } = &frame {
            if !take_text(&mut request, text) {
                return Ok(());
            }
        }
        self.store_and_acknowledge(&keys, request, frame.frame_id(), now)
    }

    /// A new request replaces its opener's undecided one on the address,
    /// as after the opener withdrew that one and asked again. The old one
    /// goes with its texts and leaves a tombstone, so late copies of it
    /// stay out. Its Accept carries over: the invitation admits only the
    /// opener's Moss id, which the new request proved too, and is sent to
    /// the new reply key from now on.
    fn take_over_undecided(
        &mut self,
        request: &mut IncomingRequest,
        now: u64,
    ) -> Result<(), String> {
        let mut book = self.contact_book().map_err(|error| error.to_string())?;
        let Some(old) = book
            .undecided_from(&request.intro, &request.address)
            .cloned()
        else {
            return Ok(());
        };
        request.accepted = old.accepted;
        let old_id = old.intro.request_id;
        // The new record is saved first, so a crash never loses an Accept.
        book.save_incoming(request.clone())
            .and_then(|()| book.remove_incoming(&old_id))
            .and_then(|()| book.tombstone(&old_id, now))
            .map_err(|error| error.to_string())?;
        drop(book);
        self.contact.inviting.remove(&old_id);
        Ok(())
    }

    /// Saves `request` and tells its opener the frame `frame_id` is stored;
    /// an accepted request's invitation goes along. The book was free since
    /// the request was read, so what a linked device added meanwhile is
    /// kept, and a request it decided is not stored again.
    fn store_and_acknowledge(
        &mut self,
        keys: &AddressKeys,
        request: IncomingRequest,
        frame_id: &str,
        now: u64,
    ) -> Result<(), String> {
        let Some(request) = self
            .contact_book()
            .map_err(|error| error.to_string())?
            .merge_incoming(request, now)
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };
        self.reply(
            keys,
            &request,
            OwnerFrame::Ack {
                request_id: request.intro.request_id,
                frame_id: frame_id.to_string(),
            },
        );
        self.answer(&request);
        Ok(())
    }
}

/// Adds `text` to `request` unless it holds it already. False when the text
/// is past the limits, so it is dropped unacknowledged; a repeat of a stored
/// text is acknowledged again however many the request holds.
fn take_text(request: &mut IncomingRequest, text: &RequestText) -> bool {
    if request
        .texts
        .iter()
        .any(|held| held.message_id == text.message_id)
    {
        return true;
    }
    if !admits_text(&request.texts, text) {
        return false;
    }
    request.texts.push(text.clone());
    true
}

/// The record an opener frame belongs to, or `None` for a new request that
/// is not taken: one on a reset address, from a blocked opener, or past the
/// pending limits. Its opener sees what it would for an offline owner, no
/// acknowledgement.
fn request_for(
    book: &AddressBook,
    address: &str,
    frame: &OpenerFrame,
    now: u64,
) -> Result<Option<IncomingRequest>, String> {
    match (book.incoming_request(&frame.request_id()), frame) {
        // A linked device decided it; the service step removes it here.
        (Some(known), _) if book.settled(known, now) => Ok(None),
        (Some(known), _) if known.address == address => Ok(Some(known.clone())),
        (Some(_), _) => Err("request of another address generation".into()),
        (None, OpenerFrame::Request(_)) if book.current_address().as_deref() != Some(address) => {
            Ok(None)
        }
        (None, OpenerFrame::Request(intro))
            if book.blocks(&intro.opener) || !book.has_room_for(intro, address) =>
        {
            Ok(None)
        }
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
