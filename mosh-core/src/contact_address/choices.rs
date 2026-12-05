//! The account's route choices in the `contact_address` table (MOSH-178):
//! which chats are trusted with the direct path and whether every contact
//! is reached only through Tor. Linked devices carry them with the rest of
//! the table, so a choice made on one device holds on all of them.
use super::book::{decode, encode};
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

const TRUST: &str = "trust:";
const ALWAYS: &str = "always-anonymous";

/// One choice, the anonymous way or not. The later choice wins; when two
/// devices chose at the same moment, the anonymous one does, so a race
/// never opens the direct path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Choice {
    anonymous: bool,
    chosen_ms: u64,
}

impl Choice {
    fn beats(&self, other: &Self) -> bool {
        (self.chosen_ms, self.anonymous) > (other.chosen_ms, other.anonymous)
    }
}

/// The choices by row: trust per chat session, and the one switch.
pub(crate) struct Choices {
    store: Arc<Persistence>,
    trust: BTreeMap<String, Choice>,
    always: Option<Choice>,
}

impl Choices {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            trust: BTreeMap::new(),
            always: None,
        }
    }

    /// Drops every choice from memory; the rows are gone already.
    pub fn clear(&mut self) {
        self.trust.clear();
        self.always = None;
    }

    /// Takes a choice row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(session) = key.strip_prefix(TRUST) {
            self.trust.insert(session.to_string(), decode(row)?);
        } else if key == ALWAYS {
            self.always = Some(decode(row)?);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether the account trusts the chat `session` with the direct path,
    /// once some device chose.
    pub fn trusted(&self, session: &str) -> Option<bool> {
        self.trust.get(session).map(|choice| !choice.anonymous)
    }

    /// Whether the account reaches every contact only through Tor, once
    /// some device chose.
    pub fn always_anonymous(&self) -> Option<bool> {
        self.always.map(|choice| choice.anonymous)
    }

    /// Records this device's choice for `session`; the same choice again
    /// changes nothing.
    pub fn choose_trust(
        &mut self,
        session: &str,
        trusted: bool,
        now: u64,
    ) -> Result<(), PersistenceError> {
        let current = self.trust.get(session).copied();
        if let Some(choice) = chosen(current, !trusted, now) {
            self.merge_trust(session, choice)?;
        }
        Ok(())
    }

    /// Records this device's "always anonymous"; the same choice again
    /// changes nothing.
    pub fn choose_always_anonymous(
        &mut self,
        enabled: bool,
        now: u64,
    ) -> Result<(), PersistenceError> {
        if let Some(choice) = chosen(self.always, enabled, now) {
            self.merge_always(choice)?;
        }
        Ok(())
    }

    /// Takes a linked device's choice for `session` when it wins.
    pub(super) fn merge_trust(
        &mut self,
        session: &str,
        remote: Choice,
    ) -> Result<(), PersistenceError> {
        if self
            .trust
            .get(session)
            .is_some_and(|local| !remote.beats(local))
        {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{TRUST}{session}"), &encode(&remote)?)?;
        self.trust.insert(session.to_string(), remote);
        Ok(())
    }

    /// Takes a linked device's "always anonymous" when it wins.
    pub(super) fn merge_always(&mut self, remote: Choice) -> Result<(), PersistenceError> {
        if self.always.is_some_and(|local| !remote.beats(&local)) {
            return Ok(());
        }
        self.store
            .put_contact_address_row(ALWAYS, &encode(&remote)?)?;
        self.always = Some(remote);
        Ok(())
    }

    pub(super) fn trust_rows(&self) -> impl Iterator<Item = (&String, &Choice)> {
        self.trust.iter()
    }

    pub(super) fn always_row(&self) -> Option<Choice> {
        self.always
    }
}

/// A new choice that wins over `current`, or `None` when it is the same.
fn chosen(current: Option<Choice>, anonymous: bool, now: u64) -> Option<Choice> {
    match current {
        Some(current) if current.anonymous == anonymous => None,
        Some(current) => Some(Choice {
            anonymous,
            chosen_ms: now.max(current.chosen_ms + 1),
        }),
        None => Some(Choice {
            anonymous,
            chosen_ms: now,
        }),
    }
}

#[cfg(test)]
#[path = "choices_tests.rs"]
mod tests;
