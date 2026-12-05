//! Trust follows the account (ADR 0058): a chat trusted or untrusted on one
//! linked device is the same on the others. The choice is a row in the
//! address table, which linked devices already sync.
use super::*;

impl PrivateDmRuntime {
    /// Trust a contact with the direct path, or take that back, on every
    /// linked device. Untrusting closes the chat's Moss room; from then on
    /// it uses Tor only.
    pub fn set_contact_trusted(
        &mut self,
        session_id: &str,
        trusted: bool,
    ) -> Result<SessionSnapshot, PrivateDmRuntimeError> {
        self.session_mut(session_id)?.set_trusted(trusted);
        self.persist_route(session_id);
        if self.sessions.persistence().is_some() {
            let chosen = self.contact_book().and_then(|mut book| {
                Ok(book.choices.choose_trust(session_id, trusted, now_ms())?)
            });
            if let Err(error) = chosen {
                dlog::write(
                    LogLevel::Warn,
                    kinds::ROOM,
                    "trust",
                    &format!("linked devices miss the choice: {error}"),
                );
            }
        }
        self.poll_session(session_id)
    }

    /// Takes the trust a linked device chose for any chat held here.
    pub(super) fn follow_trust_choices(&mut self) {
        if self.contact_book().is_err() {
            return;
        }
        let changed: Vec<(String, bool)> = match self.contact.opened() {
            Some(book) => self
                .sessions
                .values()
                .filter_map(|session| {
                    let trusted = book.choices.trusted(&session.session_id)?;
                    (trusted != session.route.trusted)
                        .then(|| (session.session_id.clone(), trusted))
                })
                .collect(),
            None => return,
        };
        for (session_id, trusted) in changed {
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.set_trusted(trusted);
                self.persist_route(&session_id);
            }
        }
    }

    fn persist_route(&mut self, session_id: &str) {
        if let Err(error) = self.sessions.persist_tail() {
            self.log_persistence_failure(session_id, &error);
        }
    }
}
