//! The owner's answers to a stored request: acknowledgements, replies and the chats accepted requests become.

use super::*;
use crate::contact_address::{seal_owner, AddressKeys, IncomingRequest, OwnerFrame, RequestIntro};

impl PrivateDmRuntime {
    /// Sends the invitation of an accepted request (again), unless a
    /// withdrawal cancelled its Accept and the service step has yet to drop
    /// it.
    pub(super) fn answer(&self, request: &IncomingRequest, now: u64) {
        let Some(book) = self.contact.opened() else {
            return;
        };
        let (Some(accepted), Some(keys)) = (
            request
                .accepted
                .as_ref()
                .filter(|accepted| !book.cancelled(accepted, now)),
            book.address.keyring().keys_for(&request.address),
        ) else {
            return;
        };
        drop(book);
        self.reply(
            &keys,
            &request.intro,
            OwnerFrame::Invite {
                request_id: request.intro.request_id,
                invite_uri: accepted.invite_uri.clone(),
            },
        );
    }

    /// Sends `frame` on the reply channel of the request `intro` opened.
    pub(super) fn reply(&self, keys: &AddressKeys, intro: &RequestIntro, frame: OwnerFrame) {
        let route = keys.route();
        let sent = seal_owner(&frame, keys, &intro.reply_key).and_then(|bytes| {
            match self.transport.publish(
                &route.room(),
                &route.reply_channel(&intro.request_id),
                &bytes,
            ) {
                Ok(()) | Err(PublishError::NoPeers(_)) => Ok(()),
                Err(PublishError::Other(error)) => Err(error),
            }
        });
        if let Err(error) = sent {
            dlog::write(
                LogLevel::Warn,
                kinds::FRAME,
                "contact address",
                &format!("could not answer: {error}"),
            );
        }
    }

    /// An accepted request retires once its opener is admitted: the chat
    /// takes its texts, and later copies of its frames are ignored.
    pub(super) fn finish_admitted_requests(&mut self) {
        let admitted: Vec<IncomingRequest> = match self.contact.opened() {
            Some(book) => book
                .requests
                .incoming()
                .filter(|request| {
                    request.accepted.as_ref().is_some_and(|accepted| {
                        self.sessions
                            .get(&accepted.session_id)
                            .is_some_and(|session| session.peer_joined)
                    })
                })
                .cloned()
                .collect(),
            None => return,
        };
        for request in admitted {
            let session_id = &request.accepted.as_ref().expect("filtered").session_id;
            if let Some(session) = self.sessions.get_mut(session_id) {
                super::import_texts(session, &request.texts, &request.intro.name, false);
            }
            self.contact.inviting.remove(&request.intro.request_id);
            if let Ok(mut book) = self.contact_book() {
                let _ = book
                    .requests
                    .retire_incoming(&request.intro.request_id, session_id);
            }
        }
    }
}
