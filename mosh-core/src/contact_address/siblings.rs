//! The account the address belongs to and its other devices, as the
//! device-link runtime reports them (ADR 0056, "The address belongs to the
//! account").
use super::address::ASKED;
use super::book::AddressBook;
use super::sent::{CHAT, OUTGOING};
use super::wake_rotations::WakeRotation;
use crate::persistence::PersistenceError;

/// How long a linked device waits for its siblings' copy of the address
/// before it creates one of its own.
const SIBLING_WAIT_MS: u64 = 10_000;

/// Rows that belong to this installation rather than to the account: its
/// own outgoing requests, the chats they became and the name it asked for.
const INSTALLATION_ROWS: [&str; 3] = [OUTGOING, CHAT, ASKED];

#[derive(Default)]
pub(crate) struct Siblings {
    account: String,
    count: usize,
    heard: bool,
    first_ask_ms: Option<u64>,
    first_rotation_ask_ms: Option<u64>,
}

impl Siblings {
    pub fn account(&self) -> &str {
        &self.account
    }

    /// Whether a linked device may still answer first: the account has
    /// others, none answered since this start, and less than 10 s passed
    /// since `first`, the first time this was asked.
    fn may_answer(&self, first: &mut Option<u64>, now: u64) -> bool {
        if self.count == 0 || self.heard {
            return false;
        }
        now < *first.get_or_insert(now) + SIBLING_WAIT_MS
    }
}

impl AddressBook {
    /// Names the account this installation belongs to and how many other
    /// devices it has. An address of another account is discarded, as a
    /// device that adopts an account takes that account's address.
    pub fn bind_account(&mut self, account: &str, siblings: usize) -> Result<(), PersistenceError> {
        if self.siblings.account != account {
            self.siblings = Siblings {
                account: account.to_string(),
                ..Default::default()
            };
        }
        self.siblings.count = siblings;
        if !self.address.bind(account)? {
            self.discard_account_rows()?;
        }
        Ok(())
    }

    /// A linked device answered a pull, with or without an address.
    pub fn heard_from_sibling(&mut self) {
        self.siblings.heard = true;
    }

    /// The request wake rotations to send now. While a linked device may
    /// still answer, as for showing the address, none: a rotation follows
    /// the address state merged with theirs, and a merge that brings an
    /// address back cancels its rotation first. Linked devices that stay
    /// closed hold it up for 10 s only.
    pub fn wake_rotations(&mut self, now: u64) -> Vec<WakeRotation> {
        let mut first = self.siblings.first_rotation_ask_ms;
        let waits = self.siblings.may_answer(&mut first, now);
        self.siblings.first_rotation_ask_ms = first;
        if waits {
            return Vec::new();
        }
        self.address.wake_rotations()
    }

    /// Whether showing the address must wait for a linked device's copy
    /// instead of creating one: the account has other devices, none has
    /// answered yet, and they have had less than 10 s since the first ask.
    pub fn awaits_siblings(&mut self, now: u64) -> bool {
        if self.address.state.is_some() {
            return false;
        }
        let mut first = self.siblings.first_ask_ms;
        let waits = self.siblings.may_answer(&mut first, now);
        self.siblings.first_ask_ms = first;
        waits
    }

    fn discard_account_rows(&mut self) -> Result<(), PersistenceError> {
        for (key, _) in self.store.contact_address_rows()? {
            if !INSTALLATION_ROWS.iter().any(|row| key.starts_with(row)) {
                self.store.delete_contact_address_row(&key)?;
            }
        }
        self.address.clear();
        self.decisions.clear();
        self.requests.clear_account();
        Ok(())
    }
}
