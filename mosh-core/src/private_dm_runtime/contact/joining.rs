//! The opener joins the chat an owner offers, and the request names that
//! chat until the app has opened it.
use super::*;
use crate::contact_address::{OutgoingRequest, SavedJoin};

impl PrivateDmRuntime {
    /// The chat `request` was joined into, while this installation holds it.
    pub(super) fn joined_chat<'a>(&self, request: &'a OutgoingRequest) -> Option<&'a str> {
        request
            .chat
            .as_deref()
            .filter(|chat| self.sessions.holds(chat))
    }

    /// Whether `request` became a chat this installation holds or took up
    /// again just now, so nothing is asked of the owner for it. A join is
    /// only saved by its first Welcome, so a restart before it loses the
    /// chat: the join then goes on from what the request saved, with the
    /// same KeyPackage, which the owner answers with the Welcome it kept.
    /// Without that the request asks again, and the owner, still waiting
    /// for the opener, answers with the invitation once more.
    pub(super) fn keeps_its_chat(&mut self, request: &OutgoingRequest) -> bool {
        if let Some(chat) = self.joined_chat(request).map(str::to_string) {
            self.forget_saved_join(request, &chat);
            return true;
        }
        if request.chat.is_none() {
            return false;
        }
        if self.resume_join(request) {
            return true;
        }
        let mut asking = request.clone();
        asking.chat = None;
        asking.join = None;
        self.save_request(asking, "could not forget a lost chat");
        true
    }

    /// Takes the join of a lost chat up again; false when the request saved
    /// none, or what it saved does not restore.
    fn resume_join(&mut self, request: &OutgoingRequest) -> bool {
        let Some(join) = request.join.clone() else {
            return false;
        };
        let resumed = self.accept_invite_restoring(
            AcceptInviteRequest {
                invite_uri: join.invite_uri,
                display_name: request.intro.name.clone(),
                listen_port: 0,
                static_peer: None,
                in_person: request.in_person,
            },
            Some((join.signer_public, join.recovery)),
        );
        match resumed {
            Ok(joined) => {
                if let Some(session) = self.sessions.get_mut(&joined.session_id) {
                    super::import_texts(session, &request.texts, &request.intro.name, true);
                }
                true
            }
            Err(error) => {
                dlog::write(
                    LogLevel::Warn,
                    kinds::REHYDRATE,
                    "contact request",
                    &format!("could not take the join up again: {error}"),
                );
                false
            }
        }
    }

    /// The chat is saved once its Welcome arrived: the join material has
    /// done its work and leaves the request.
    fn forget_saved_join(&mut self, request: &OutgoingRequest, chat: &str) {
        let joined = (self.sessions.get(chat)).is_some_and(|session| session.crypto.is_ready());
        if request.join.is_some() && joined {
            let mut settled = request.clone();
            settled.join = None;
            self.save_request(settled, "could not drop a finished join");
        }
    }

    fn save_request(&mut self, request: OutgoingRequest, failure: &str) {
        let saved = self
            .contact_book()
            .and_then(|mut book| Ok(book.sent.save_outgoing(request)?));
        if let Err(error) = saved {
            dlog::write(
                LogLevel::Warn,
                kinds::PERSIST,
                "contact request",
                &format!("{failure}: {error}"),
            );
        }
    }

    /// The app has opened the chat a sent request became: the request
    /// retires, and opening its link again leads to the chat. A request
    /// that is gone or has not become a chat is left as it is.
    pub fn dismiss_joined_contact_request(
        &mut self,
        request_id: &str,
    ) -> Result<(), ContactAddressError> {
        let id = super::request_id(request_id)?;
        let request = self
            .contact_book()?
            .sent
            .outgoing()
            .find(|request| request.intro.request_id == id)
            .cloned();
        let Some(request) = request else {
            return Ok(());
        };
        if let Some(chat) = self.joined_chat(&request).map(str::to_string) {
            self.contact_book()?
                .sent
                .retire_outgoing(&request.address().address_key, &chat)?;
        }
        Ok(())
    }

    /// The first valid invitation wins: join the chat, carry the texts over
    /// and leave the route, unless a withdrawal is still owed there. The
    /// request names the chat until it retires.
    pub(super) fn join_offered_chat(
        &mut self,
        mut request: OutgoingRequest,
        invite_uri: &str,
    ) -> Result<(), String> {
        let target = super::super::invite_ownership::target_peer(invite_uri)?;
        let own = self.transport.local_account().map(AccountId::into_string);
        if target.is_none() || target != own {
            return Err("invitation is not for this installation".into());
        }
        let joined = self
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite_uri.to_string(),
                display_name: request.intro.name.clone(),
                listen_port: 0,
                static_peer: None,
                in_person: request.in_person,
            })
            .map_err(|error| error.to_string())?;
        if let Some(session) = self.sessions.get_mut(&joined.session_id) {
            super::import_texts(session, &request.texts, &request.intro.name, true);
        }
        let address = request.address();
        request.join = self.saved_join(&joined.session_id, invite_uri);
        request.chat = Some(joined.session_id);
        self.contact_book()
            .map_err(|error| error.to_string())?
            .sent
            .save_outgoing(request)
            .map_err(|error| error.to_string())?;
        self.leave_route_if_idle(&address);
        Ok(())
    }

    /// What the join of `chat` goes on from after a restart. Without it the
    /// request only asks again, as before.
    fn saved_join(&self, chat: &str, invite_uri: &str) -> Option<SavedJoin> {
        Some(SavedJoin {
            invite_uri: invite_uri.to_string(),
            signer_public: self.session_signer_public(chat).ok()?,
            recovery: self.join_recovery(chat).ok()?,
        })
    }
}
