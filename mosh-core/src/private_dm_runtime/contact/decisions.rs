//! The owner's Delete and Block (ADR 0056, "Request states"). Both remove
//! the request and leave a tombstone; Block also lists the opener's Moss id.
//! The opener is told nothing: its later frames go unanswered.
use super::*;
use crate::contact_address::IncomingRequest;

impl PrivateDmRuntime {
    /// Delete: an incoming request goes, with its minted invitation, and
    /// leaves a tombstone so repeats do not bring it back. An outgoing
    /// request is withdrawn, here and on the owner's devices.
    pub fn delete_contact_request(&mut self, request_id: &str) -> Result<(), ContactAddressError> {
        self.drain_inbound();
        let id = super::request_id(request_id)?;
        if self
            .contact_book()?
            .requests
            .incoming_request(&id)
            .is_some()
        {
            self.close_request(&id, now_ms())?;
            return Ok(());
        }
        self.withdraw_outgoing(&id)
    }

    /// Block: Delete, and requests from the opener's Moss id are dropped
    /// from now on.
    pub fn block_contact_request(&mut self, request_id: &str) -> Result<(), ContactAddressError> {
        self.drain_inbound();
        let id = super::request_id(request_id)?;
        let opener = self
            .contact_book()?
            .requests
            .incoming_request(&id)
            .map(|request| request.intro.opener.clone())
            .ok_or(ContactAddressError::MissingRequest)?;
        self.block_opener(&opener, None)
    }

    /// Block on an accepted chat: the counterpart's account and MLS signer
    /// go on the blocklist and the chat is closed.
    pub fn block_contact_chat(&mut self, session_id: &str) -> Result<(), ContactAddressError> {
        self.drain_inbound();
        let session = self
            .sessions
            .get(session_id)
            .ok_or(ContactAddressError::MissingRequest)?;
        let account = session
            .peer_account
            .clone()
            .ok_or_else(|| failed("the chat has no proven account"))?;
        let signer = counterpart_signer(session);
        self.block_opener(&account, signer)?;
        self.close_session(session_id).map_err(failed)?;
        Ok(())
    }

    fn block_opener(
        &mut self,
        opener: &AccountId,
        signer: Option<String>,
    ) -> Result<(), ContactAddressError> {
        let now = now_ms();
        let requests: Vec<[u8; 16]> = self
            .contact_book()?
            .requests
            .incoming()
            .filter(|request| &request.intro.opener == opener)
            .map(|request| request.intro.request_id)
            .collect();
        for id in requests {
            self.close_request(&id, now)?;
        }
        self.contact_book()?.decisions.block(opener, signer, now)?;
        Ok(())
    }

    /// Applies what linked devices decided. A request deleted or blocked
    /// there goes here too, with the invitation this device minted for it.
    /// A request that became a chat through another device's invitation
    /// retires into that chat once it is here, and this device's own unused
    /// invitation is withdrawn.
    pub(super) fn settle_contact_requests(&mut self, now: u64) {
        self.close_blocked_chats();
        let settled: Vec<(IncomingRequest, Option<String>)> = match self.contact.opened() {
            Some(book) => book
                .requests
                .incoming()
                .filter(|request| book.settled(request, now))
                .map(|request| {
                    let chat = book.requests.admitted_as(&request.intro.request_id);
                    (request.clone(), chat.map(str::to_string))
                })
                .collect(),
            None => return,
        };
        for (request, chat) in settled {
            let settled = match chat {
                None => self.close_request(&request.intro.request_id, now),
                Some(chat) => self.retire_elsewhere(&request, &chat, now),
            };
            if let Err(error) = settled {
                dlog::write(
                    LogLevel::Warn,
                    kinds::ROOM,
                    "contact address",
                    &format!("could not settle a request: {error}"),
                );
            }
        }
        // After the merge, so an Accept a merge carried over from a
        // withdrawn request goes in the same step.
        self.merge_duplicate_requests(now);
        if let Err(error) = self.drop_cancelled_accepts(now) {
            dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                "contact address",
                &format!("could not cancel an Accept: {error}"),
            );
        }
    }

    /// Returns to `pending` every request holding an Accept that a
    /// withdrawal or Delete of a request that held it cancelled, and
    /// withdraws that invitation. It reaches a request that took the Accept
    /// over before the withdrawal arrived, directly or from a linked device.
    pub(super) fn drop_cancelled_accepts(&mut self, now: u64) -> Result<(), ContactAddressError> {
        let cancelled: Vec<IncomingRequest> = {
            let book = self.contact_book()?;
            book.undecided(now)
                .filter(|request| {
                    request
                        .accepted
                        .as_ref()
                        .is_some_and(|accepted| book.cancelled(accepted, now))
                })
                .cloned()
                .collect()
        };
        for request in cancelled {
            let Some(accepted) = &request.accepted else {
                continue;
            };
            self.contact.inviting.remove(&request.intro.request_id);
            self.contact_book()?
                .requests
                .save_incoming(IncomingRequest {
                    accepted: None,
                    ..request.clone()
                })?;
            self.withdraw_invitation(&accepted.session_id)?;
        }
        Ok(())
    }

    /// A request that became `chat` through another device's invitation.
    /// This device's own invitation is withdrawn at once. The chat reaches
    /// this device through linked admission (ADR 0030) on its own schedule,
    /// so the request waits for it and hands it its texts before it
    /// retires; a chat that has not come within the tombstone period is not
    /// waited for any longer.
    fn retire_elsewhere(
        &mut self,
        request: &IncomingRequest,
        chat: &str,
        now: u64,
    ) -> Result<(), ContactAddressError> {
        let id = request.intro.request_id;
        self.contact.inviting.remove(&id);
        if let Some(own) = request
            .accepted
            .as_ref()
            .filter(|own| own.session_id != chat)
        {
            // Saved first: withdrawing drains, which settles again.
            self.contact_book()?
                .requests
                .save_incoming(IncomingRequest {
                    accepted: None,
                    ..request.clone()
                })?;
            self.withdraw_invitation(&own.session_id)?;
        }
        match self.sessions.get_mut(chat) {
            Some(session) => {
                super::import_texts(session, &request.texts, &request.intro.name, false)
            }
            None if !request.waited_out(now) => return Ok(()),
            None => {}
        }
        Ok(self.contact_book()?.requests.remove_incoming(&id)?)
    }

    /// Closes this device's copy of every chat whose counterpart a linked
    /// device blocked, as the Block there closed it. The blocked signer
    /// names that one chat, so a later chat with the same person stays.
    fn close_blocked_chats(&mut self) {
        let blocked: Vec<String> = match self.contact.opened() {
            Some(book) => book
                .decisions
                .blocked_signers()
                .map(str::to_string)
                .collect(),
            None => return,
        };
        if blocked.is_empty() {
            return;
        }
        let chats: Vec<String> = self
            .sessions
            .values()
            .filter(|session| {
                let members = session.crypto.member_signers();
                blocked
                    .iter()
                    .any(|signer| members.contains(signer) && !session.is_own_signer(signer))
            })
            .map(|session| session.session_id.clone())
            .collect();
        for chat in chats {
            if let Err(error) = self.close_session(&chat) {
                dlog::write(
                    LogLevel::Warn,
                    kinds::ROOM,
                    "contact address",
                    &format!("could not close a blocked chat: {error}"),
                );
            }
        }
    }

    pub(super) fn withdraw_invitation(
        &mut self,
        session_id: &str,
    ) -> Result<(), ContactAddressError> {
        match self.delete_pending_invite(session_id) {
            Ok(_) | Err(PrivateDmRuntimeError::MissingSession) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }

    /// Removes an incoming request with a tombstone and withdraws the
    /// invitation Accept minted for it. A request whose opener was admitted
    /// is already retired into its chat by the drain before any decision,
    /// so the invitation is still unused here. An invitation a newer request
    /// of the opener took over stays with that one, and so does the
    /// tombstone of a request a replacement left behind: it was replaced,
    /// not deleted.
    pub(super) fn close_request(
        &mut self,
        id: &[u8; 16],
        now: u64,
    ) -> Result<(), ContactAddressError> {
        let unused = {
            let mut book = self.contact_book()?;
            let request = book
                .requests
                .incoming_request(id)
                .cloned()
                .ok_or(ContactAddressError::MissingRequest)?;
            if !book.decisions.deleted(id, now) {
                book.decisions.tombstone(id, now)?;
            }
            book.requests.remove_incoming(id)?;
            request.accepted.filter(|accepted| {
                !book.requests.incoming().any(|other| {
                    other
                        .accepted
                        .as_ref()
                        .is_some_and(|taken| taken.session_id == accepted.session_id)
                })
            })
        };
        self.contact.inviting.remove(id);
        match unused {
            Some(accepted) => self.withdraw_invitation(&accepted.session_id),
            None => Ok(()),
        }
    }
}

/// The other side's MLS signer: the one its invitation admitted, or the
/// group's first member that is not this account's.
fn counterpart_signer(session: &PrivateDmSession) -> Option<String> {
    let admitted = session
        .invitation
        .as_ref()
        .and_then(|invite| invite.admitted_signer.clone());
    admitted.or_else(|| {
        session
            .crypto
            .member_signers()
            .into_iter()
            .find(|signer| !session.is_own_signer(signer))
    })
}
