//! The opener joins the chat an owner offers, and the request names that
//! chat until the app has opened it.
use super::*;
use crate::contact_address::OutgoingRequest;

impl PrivateDmRuntime {
    /// The chat `request` was joined into, while this installation holds it.
    pub(super) fn joined_chat<'a>(&self, request: &'a OutgoingRequest) -> Option<&'a str> {
        request
            .chat
            .as_deref()
            .filter(|chat| self.sessions.holds(chat))
    }

    /// A join is only saved by its first Welcome, so a restart before it
    /// loses the chat. The request then asks again, and the owner, still
    /// waiting for the opener, answers with the invitation once more.
    /// Returns whether the request had a lost chat to forget.
    pub(super) fn forget_lost_chat(&mut self, request: &OutgoingRequest) -> bool {
        if request.chat.is_none() {
            return false;
        }
        let mut asking = request.clone();
        asking.chat = None;
        let saved = self
            .contact_book()
            .and_then(|mut book| Ok(book.requests.save_outgoing(asking)?));
        if let Err(error) = saved {
            dlog::write(
                LogLevel::Warn,
                kinds::PERSIST,
                "contact request",
                &format!("could not forget a lost chat: {error}"),
            );
        }
        true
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
            .requests
            .outgoing()
            .find(|request| request.intro.request_id == id)
            .cloned();
        let Some(request) = request else {
            return Ok(());
        };
        if let Some(chat) = self.joined_chat(&request).map(str::to_string) {
            self.contact_book()?
                .requests
                .retire_outgoing(&request.address().address_key, &chat)?;
        }
        Ok(())
    }

    /// The first valid invitation wins: join the chat, carry the texts over
    /// and leave the route. The request names the chat until it retires.
    pub(super) fn join_offered_chat(
        &mut self,
        mut request: OutgoingRequest,
        invite_uri: &str,
    ) -> Result<(), String> {
        let target = super::super::invite_ownership::target_peer(invite_uri)?;
        if target.is_none() || target != self.transport.local_peer_id() {
            return Err("invitation is not for this installation".into());
        }
        let joined = self
            .accept_invite(AcceptInviteRequest {
                invite_uri: invite_uri.to_string(),
                display_name: request.intro.name.clone(),
                listen_port: 0,
                static_peer: None,
            })
            .map_err(|error| error.to_string())?;
        if let Some(session) = self.sessions.get_mut(&joined.session_id) {
            super::import_texts(session, &request.texts, &request.intro.name, true);
        }
        let address = request.address();
        let channels = super::opener::route_channels(&request);
        request.chat = Some(joined.session_id);
        self.contact_book()
            .map_err(|error| error.to_string())?
            .requests
            .save_outgoing(request)
            .map_err(|error| error.to_string())?;
        self.contact
            .joined
            .remove(&hex::encode(address.address_key));
        if let Some(rooms) = self.transport.anonymous_rooms() {
            rooms.leave(&address.route().room(), &channels);
        }
        Ok(())
    }
}
