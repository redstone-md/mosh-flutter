//! The account the address belongs to and its other devices, as the
//! device-link runtime reports them (ADR 0056, "The address belongs to the
//! account").
use super::address::ASKED;
use super::book::AddressBook;
use super::sent::{CHAT, OUTGOING, WITHDRAWN};
use super::wake_rotations::WakeRotation;
use crate::persistence::PersistenceError;

/// How long a linked device waits for its siblings' copy of the address
/// before it creates one of its own.
const SIBLING_WAIT_MS: u64 = 10_000;

/// Rows that belong to this installation rather than to the account: its
/// own outgoing requests, its withdrawals, the chats they became and the
/// name it asked for.
const INSTALLATION_ROWS: [&str; 4] = [OUTGOING, WITHDRAWN, CHAT, ASKED];

#[derive(Default)]
pub(crate) struct Siblings {
    account: String,
    /// This installation's account id, which names its own onion service
    /// for the address.
    installation: String,
    /// Every installation of the account, as the roster last named them.
    roster: Vec<String>,
    count: usize,
    heard: bool,
    first_ask_ms: Option<u64>,
    first_rotation_ask_ms: Option<u64>,
}

impl Siblings {
    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn installation(&self) -> &str {
        &self.installation
    }

    /// Whether a linked device may still answer: the account has others
    /// and none answered since this start.
    fn unheard(&self) -> bool {
        self.count > 0 && !self.heard
    }
}

/// Whether linked devices are still within their 10 s since `first`, the
/// first time this wait was asked about.
fn within_wait(first: &mut Option<u64>, now: u64) -> bool {
    now < *first.get_or_insert(now) + SIBLING_WAIT_MS
}

impl AddressBook {
    /// Names the account this installation belongs to and every
    /// installation it has, this one included. An address of another
    /// account is discarded, as a device that adopts an account takes that
    /// account's address.
    pub fn bind_account(
        &mut self,
        account: &str,
        installations: &[String],
    ) -> Result<(), PersistenceError> {
        if self.siblings.account != account {
            self.siblings = Siblings {
                account: account.to_string(),
                installation: std::mem::take(&mut self.siblings.installation),
                ..Default::default()
            };
        }
        self.siblings.count = installations.len().saturating_sub(1);
        self.siblings.roster = installations.to_vec();
        self.name_hosts();
        if !self.address.bind(account)? {
            self.discard_account_rows()?;
        }
        Ok(())
    }

    /// Names this installation, which hosts the address under a key of its
    /// own whether or not it was ever linked.
    pub fn bind_installation(&mut self, installation: &str) {
        if self.siblings.installation != installation {
            self.siblings.installation = installation.to_string();
            self.name_hosts();
        }
    }

    /// The installations the link names: the roster's and this one.
    fn name_hosts(&mut self) {
        let mut hosts = self.siblings.roster.clone();
        hosts.push(self.siblings.installation.clone());
        hosts.retain(|host| !host.is_empty());
        hosts.sort();
        hosts.dedup();
        self.address.installations = hosts;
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
        if self.siblings.unheard() && within_wait(&mut self.siblings.first_rotation_ask_ms, now) {
            return Vec::new();
        }
        self.address.wake_rotations()
    }

    /// Whether showing the address must wait for a linked device's copy
    /// instead of creating one: the account has other devices, none has
    /// answered yet, and they have had less than 10 s since the first ask.
    pub fn awaits_siblings(&mut self, now: u64) -> bool {
        self.address.state.is_none()
            && self.siblings.unheard()
            && within_wait(&mut self.siblings.first_ask_ms, now)
    }

    fn discard_account_rows(&mut self) -> Result<(), PersistenceError> {
        for (key, _) in self.store.contact_address_rows()? {
            if !INSTALLATION_ROWS.iter().any(|row| key.starts_with(row)) {
                self.store.delete_contact_address_row(&key)?;
            }
        }
        self.address.clear();
        self.decisions.clear();
        self.choices.clear();
        self.requests.clear_account();
        Ok(())
    }
}
