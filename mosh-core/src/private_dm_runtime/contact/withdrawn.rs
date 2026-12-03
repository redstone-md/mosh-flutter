//! The owner's side of a withdrawal (ADR 0056, "Request states"). An
//! undecided request goes with a tombstone, its background alert and the
//! invitation an Accept minted; a request that became a chat stays one.
//! A withdrawal is acknowledged only where asking again would get an
//! acknowledgement too, so it tells the opener nothing a new request would
//! not: never for a blocked opener, and for a request this device does not
//! hold only when it would take a new request from the opener now.
use super::*;
use crate::contact_address::{
    verify_opener, AddressKeys, OpenerFrame, OwnerFrame, RequestIntro, WITHDRAW_FRAME_ID,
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
        if self.withdraw_request(held.is_some(), carried, address, now)? {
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

    /// Closes the withdrawn request; false when the withdrawal goes
    /// unacknowledged, as a request frame in its place would. A request
    /// this device does not hold still leaves a tombstone, so a linked
    /// device that holds it drops it once they sync; each such tombstone
    /// takes a token of the new-request bucket.
    fn withdraw_request(
        &mut self,
        held: bool,
        carried: &RequestIntro,
        address: &str,
        now: u64,
    ) -> Result<bool, String> {
        let id = carried.request_id;
        let (silent, closed) = {
            let book = self.contact_book().map_err(|error| error.to_string())?;
            let takes_new = book.address.current().as_deref() == Some(address)
                && book.requests.has_room_for(carried, address);
            (
                book.decisions.blocks(&carried.opener) || (!held && !takes_new),
                book.requests.admitted(&id) || book.decisions.deleted(&id, now),
            )
        };
        let withdrawn = if silent {
            return Ok(false);
        } else if closed {
            self.withdraw_closed(&id, now)
        } else if held {
            self.close_request(&id, now)
        } else if !self.contact.bucket.take(now) {
            return Ok(false);
        } else {
            self.contact_book()
                .and_then(|mut book| Ok(book.decisions.tombstone(&id, now)?))
        };
        withdrawn.map(|()| true).map_err(|error| error.to_string())
    }

    /// Withdraws a request already closed here. A chat stays one, and a
    /// Delete the service step applies. A request a newer one replaced is
    /// withdrawn still: its tombstone lasts as a withdrawal's, and the
    /// Accept the newer request took over is cancelled.
    fn withdraw_closed(&mut self, id: &[u8; 16], now: u64) -> Result<(), ContactAddressError> {
        {
            let mut book = self.contact_book()?;
            if book.requests.admitted(id) || book.decisions.cancels_accept(id, now) {
                return Ok(());
            }
            book.decisions.tombstone(id, now)?;
        }
        self.drop_cancelled_accepts(now)
    }
}
