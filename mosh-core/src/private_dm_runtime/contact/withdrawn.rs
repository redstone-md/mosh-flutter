//! The owner's side of a withdrawal (ADR 0056, "Request states"). An
//! undecided request goes with a tombstone, its background alert and the
//! invitation an Accept minted; a request that became a chat stays one.
//! Every authentic withdrawal is acknowledged alike, so the opener learns
//! only that some owner device is online.
use super::*;
use crate::contact_address::{
    verify_opener, AddressKeys, IncomingRequest, OpenerFrame, OwnerFrame, RequestIntro,
    WITHDRAW_FRAME_ID,
};
use crate::org_envelope::OrgSigned;

impl PrivateDmRuntime {
    /// A withdrawal on the route of `address`. A request this device holds
    /// is withdrawn only by the key it was made with; one it does not hold
    /// is checked against the carried intro and its Moss identity proof.
    pub(super) fn receive_withdrawal(
        &mut self,
        keys: &AddressKeys,
        address: &str,
        frame: &OpenerFrame,
        signed: OrgSigned,
        now: u64,
    ) -> Result<(), String> {
        let OpenerFrame::Withdraw(carried) = frame else {
            return Err("not a withdrawal".into());
        };
        // An opener admitted meanwhile has its chat; the request retires
        // into it rather than closing the invitation it joined through.
        self.finish_admitted_requests();
        let held = self
            .contact_book()
            .map_err(|error| error.to_string())?
            .requests
            .incoming_request(&carried.request_id)
            .cloned();
        if held.as_ref().is_some_and(|held| held.address != address) {
            return Err("request of another address generation".into());
        }
        let intro = held.as_ref().map_or(carried, |held| &held.intro).clone();
        verify_opener(frame, signed, &intro.request_key, &keys.address_public())?;
        if self.withdraw_request(held, carried, now)? {
            self.reply(
                keys,
                &intro,
                OwnerFrame::Ack {
                    request_id: intro.request_id,
                    frame_id: WITHDRAW_FRAME_ID.to_string(),
                },
            );
        }
        Ok(())
    }

    /// Closes the withdrawn request; false when the withdrawal is not taken
    /// now and goes unacknowledged. A request this device does not hold
    /// still leaves a tombstone, so a linked device that holds it drops it
    /// once they sync; each such tombstone takes a token of the new-request
    /// bucket.
    fn withdraw_request(
        &mut self,
        held: Option<IncomingRequest>,
        carried: &RequestIntro,
        now: u64,
    ) -> Result<bool, String> {
        let id = carried.request_id;
        let closed = {
            let book = self.contact_book().map_err(|error| error.to_string())?;
            book.requests.admitted(&id)
                || book.decisions.deleted(&id, now)
                || book.decisions.blocks(&carried.opener)
        };
        let withdrawn = match held {
            // A chat, or a decision the service step applies here.
            _ if closed => Ok(()),
            Some(_) => self.close_request(&id, now),
            None if !self.contact.bucket.take(now) => return Ok(false),
            None => self
                .contact_book()
                .and_then(|mut book| Ok(book.decisions.tombstone(&id, now)?)),
        };
        withdrawn.map(|()| true).map_err(|error| error.to_string())
    }
}
