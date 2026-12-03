//! The opener withdraws a request (ADR 0056, "Request states"). Like the
//! request itself, the withdrawal is repeated on the request channel, across
//! restarts, until an owner device acknowledges it or it expires; then the
//! route is left.
use super::*;
use crate::contact_address::{open_owner, OutgoingRequest, OwnerFrame, WITHDRAW_FRAME_ID};

impl PrivateDmRuntime {
    /// Withdraws an outgoing request. One that became a chat here only
    /// goes from the list; any other is withdrawn on the owner's devices
    /// too.
    pub(super) fn withdraw_outgoing(&mut self, id: &[u8; 16]) -> Result<(), ContactAddressError> {
        let request = self
            .contact_book()?
            .sent
            .outgoing()
            .find(|request| request.intro.request_id == *id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        let address = request.address();
        if self.joined_chat(&request).is_some() {
            self.contact_book()?
                .sent
                .remove_outgoing(&address.address_key)?;
            self.leave_route_if_idle(&address);
            return Ok(());
        }
        self.contact_book()?.sent.withdraw(request, now_ms())?;
        // The withdrawal goes now and is repeated from 2 s.
        if let Some(guest) = self
            .contact
            .joined
            .get_mut(&hex::encode(address.address_key))
        {
            guest.repeats = Repeats::default();
        }
        self.repeat_outgoing(now_ms());
        Ok(())
    }

    /// Ends the withdrawals no owner device acknowledged while a tombstone
    /// of their request would have lasted.
    pub(super) fn expire_withdrawals(&mut self, now: u64) {
        let expired: Vec<OutgoingRequest> = match self.contact.opened() {
            Some(book) => book
                .sent
                .withdrawals()
                .filter(|withdrawal| withdrawal.expired(now))
                .map(|withdrawal| withdrawal.request.clone())
                .collect(),
            None => return,
        };
        for request in expired {
            self.end_withdrawal(&request);
        }
    }

    /// An owner reply on the reply channel of a withdrawn request, or
    /// `None` when `channel` belongs to no withdrawal. Its acknowledgement
    /// ends the withdrawal; an invitation that crossed it is ignored.
    pub(super) fn receive_withdrawal_reply(
        &mut self,
        channel: &str,
        payload: &[u8],
    ) -> Option<Result<(), String>> {
        let request = self
            .contact
            .opened()?
            .sent
            .withdrawals()
            .map(|withdrawal| &withdrawal.request)
            .find(|request| {
                request
                    .address()
                    .route()
                    .reply_channel(&request.intro.request_id)
                    == channel
            })
            .cloned()?;
        Some(self.take_withdrawal_reply(&request, payload))
    }

    fn take_withdrawal_reply(
        &mut self,
        request: &OutgoingRequest,
        payload: &[u8],
    ) -> Result<(), String> {
        let frame = open_owner(
            payload,
            &request.reply_private,
            &request.address().address_key,
        )?;
        if frame.request_id() != request.intro.request_id {
            return Err("reply names another request".into());
        }
        if matches!(&frame, OwnerFrame::Ack { frame_id, .. } if frame_id == WITHDRAW_FRAME_ID) {
            self.end_withdrawal(request);
        }
        Ok(())
    }

    fn end_withdrawal(&mut self, request: &OutgoingRequest) {
        let ended = self
            .contact_book()
            .and_then(|mut book| Ok(book.sent.remove_withdrawal(&request.intro.request_id)?));
        match ended {
            Ok(()) => self.leave_route_if_idle(&request.address()),
            Err(error) => dlog::write(
                LogLevel::Warn,
                kinds::PERSIST,
                "contact request",
                &format!("could not end a withdrawal: {error}"),
            ),
        }
    }
}
