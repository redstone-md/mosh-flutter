//! The owner's side of an in-person meeting (`contact_address/meeting.rs`):
//! a request that brings back a secret this device's QR showed names its
//! scanner and a code on the QR's screen. Only the user's confirmation that
//! the scanner's screen shows the same code trusts the chat, and accepts
//! the request; the trust is a choice like the user's own, so linked
//! devices follow it once some owner device accepted.
use super::*;
use crate::contact_address::{
    split_meeting, ContactRequestSnapshot, Meeting, MeetingSecret, Redemption, RequestIntro,
};

impl PrivateDmRuntime {
    /// Notes a new request that brought back a secret some QR showed.
    pub(super) fn note_meeting(&mut self, intro: &RequestIntro, now: u64) {
        let Some(secret) = intro.met else {
            return;
        };
        let by = Redemption {
            request_id: intro.request_id,
            request_key: &intro.request_key,
            name: &intro.name,
        };
        self.contact.meetings.redeem(&secret, by, now);
    }

    /// Where the meeting of the QR `qr` this device shows stands.
    pub(crate) fn contact_meeting(&mut self, qr: &str) -> Meeting {
        match qr_secret(qr) {
            Some(secret) => self.contact.meetings.view(&secret, now_ms()),
            None => Meeting::Ended,
        }
    }

    /// The user saw the scanner's code on its screen: its request is
    /// accepted and its chat trusted. A meeting nobody or two requests
    /// redeemed trusts nobody.
    pub fn confirm_contact_meeting(
        &mut self,
        qr: &str,
    ) -> Result<ContactRequestSnapshot, ContactAddressError> {
        let id = qr_secret(qr)
            .and_then(|secret| self.contact.meetings.confirm(&secret, now_ms()))
            .ok_or(ContactAddressError::MissingRequest)?;
        self.contact.met.insert(id);
        let accepted = self.accept_contact_request(&hex::encode(id))?;
        // Trusted now rather than on the next step, which a closing app
        // may never take: the choice is stored, the set above is not.
        self.trust_met_chats(now_ms());
        Ok(accepted)
    }

    /// The QR closed or the user said the scanner is someone else: the
    /// secret counts for nobody.
    pub fn end_contact_meeting(&mut self, qr: &str) {
        if let Some(secret) = qr_secret(qr) {
            self.contact.meetings.end(&secret);
        }
    }

    /// Trusts the chat each confirmed request became once some owner device
    /// accepted it.
    pub(super) fn trust_met_chats(&mut self, now: u64) {
        if self.contact.met.is_empty() {
            return;
        }
        let mut met = std::mem::take(&mut self.contact.met);
        if let Ok(mut book) = self.contact_book() {
            met.retain(|id| {
                let Some(accepted) = book
                    .requests
                    .incoming_request(id)
                    .and_then(|request| request.accepted.clone())
                else {
                    return true;
                };
                let chosen = book.choices.choose_trust(&accepted.session_id, true, now);
                if let Err(error) = &chosen {
                    dlog::write(
                        LogLevel::Warn,
                        kinds::ROOM,
                        "trust",
                        &format!("a chat met in person stays untrusted for now: {error}"),
                    );
                }
                chosen.is_err()
            });
        }
        self.contact.met.extend(met);
    }
}

fn qr_secret(qr: &str) -> Option<MeetingSecret> {
    split_meeting(qr.trim()).1
}
