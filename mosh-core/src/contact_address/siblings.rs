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
}

impl Siblings {
    pub fn account(&self) -> &str {
        &self.account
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

    /// The request wake rotations to send now. None until a linked device
    /// has answered since this start, so a rotation follows the address
    /// state merged with theirs: a merge that brings an address back
    /// cancels its rotation first.
    pub fn wake_rotations(&self) -> Vec<WakeRotation> {
        if self.siblings.count > 0 && !self.siblings.heard {
            return Vec::new();
        }
        self.address.wake_rotations()
    }

    /// Whether showing the address must wait for a linked device's copy
    /// instead of creating one: the account has other devices, none has
    /// answered yet, and they have had less than 10 s since the first ask.
    pub fn awaits_siblings(&mut self, now: u64) -> bool {
        if self.address.state.is_some() || self.siblings.count == 0 || self.siblings.heard {
            return false;
        }
        let first = *self.siblings.first_ask_ms.get_or_insert(now);
        now < first + SIBLING_WAIT_MS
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
