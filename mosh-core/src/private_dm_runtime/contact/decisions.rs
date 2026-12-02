//! The owner's Delete and Block (ADR 0056, "Request states"). Both remove
//! the request and leave a tombstone; Block also lists the opener's Moss id.
//! The opener is told nothing: its later frames go unanswered.
use super::*;

impl PrivateDmRuntime {
    /// Delete: an incoming request goes, with its minted invitation, and
    /// leaves a tombstone so repeats do not bring it back. An outgoing
    /// request is withdrawn and its route left.
    pub fn delete_contact_request(&mut self, request_id: &str) -> Result<(), ContactAddressError> {
        self.drain_inbound();
        let id = super::request_id(request_id)?;
        if self.contact_book()?.incoming_request(&id).is_some() {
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
            .incoming_request(&id)
            .map(|request| request.intro.opener.clone())
            .ok_or(ContactAddressError::MissingRequest)?;
        self.block_opener(&opener, None)
    }

    /// Block on an accepted chat: the counterpart's Moss id and MLS signer
    /// go on the blocklist and the chat is closed.
    pub fn block_contact_chat(&mut self, session_id: &str) -> Result<(), ContactAddressError> {
        self.drain_inbound();
        let session = self
            .sessions
            .get(session_id)
            .ok_or(ContactAddressError::MissingRequest)?;
        let moss_id = session
            .peer_moss_id
            .clone()
            .ok_or_else(|| failed("the chat has no proven Moss id"))?;
        let signer = counterpart_signer(session);
        self.block_opener(&moss_id, signer)?;
        self.close_session(session_id).map_err(failed)?;
        Ok(())
    }

    fn block_opener(
        &mut self,
        moss_id: &str,
        signer: Option<String>,
    ) -> Result<(), ContactAddressError> {
        let now = now_ms();
        let book = self.contact_book()?;
        let requests: Vec<[u8; 16]> = book
            .incoming()
            .filter(|request| request.intro.opener == moss_id)
            .map(|request| request.intro.request_id)
            .collect();
        let mut signer = signer;
        for id in requests {
            signer = signer.or(self.close_request(&id, now)?);
        }
        self.contact_book()?.block(moss_id, signer, now)?;
        Ok(())
    }

    /// Removes an incoming request with a tombstone and closes the
    /// invitation Accept minted for it. Returns the MLS signer that
    /// invitation already admitted, if any.
    fn close_request(
        &mut self,
        id: &[u8; 16],
        now: u64,
    ) -> Result<Option<String>, ContactAddressError> {
        let book = self.contact_book()?;
        let request = book
            .incoming_request(id)
            .cloned()
            .ok_or(ContactAddressError::MissingRequest)?;
        book.tombstone(id, now)?;
        book.remove_incoming(id)?;
        self.contact.inviting.remove(id);
        let Some(accepted) = request.accepted else {
            return Ok(None);
        };
        let signer = self.sessions.get(&accepted.session_id).and_then(|session| {
            session
                .invitation
                .as_ref()
                .and_then(|invite| invite.admitted_signer.clone())
        });
        if !matches!(self.delete_pending_invite(&accepted.session_id), Ok(true)) {
            let _ = self.close_session(&accepted.session_id);
        }
        Ok(signer)
    }
}

/// The other side's MLS signer: the one its invitation admitted, or the
/// group's other member.
fn counterpart_signer(session: &PrivateDmSession) -> Option<String> {
    let admitted = session
        .invitation
        .as_ref()
        .and_then(|invite| invite.admitted_signer.clone());
    admitted.or_else(|| {
        let own = hex::encode(session.crypto.signer_public());
        session
            .crypto
            .member_signers()
            .into_iter()
            .find(|signer| *signer != own)
    })
}
