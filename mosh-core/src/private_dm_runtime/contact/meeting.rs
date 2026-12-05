//! The owner's side of an in-person meeting (`contact_address/meeting.rs`):
//! a request that brings back a secret this device's QR showed becomes a
//! trusted chat, whichever owner device accepts it. The trust is a choice
//! like the user's own, so linked devices follow it.
use super::*;
use crate::contact_address::RequestIntro;

impl PrivateDmRuntime {
    /// Notes a new request whose opener read this device's QR.
    pub(super) fn note_meeting(&mut self, intro: &RequestIntro, now: u64) {
        if intro
            .met
            .is_some_and(|secret| self.contact.meetings.redeem(&secret, now))
        {
            self.contact.met.insert(intro.request_id);
        }
    }

    /// Trusts the chat each met request became once some owner device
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
