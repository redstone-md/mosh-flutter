//! The owner's lasting decisions in the `contact_address` table (ADR 0056):
//! tombstones of deleted requests and the account blocklist. Each is one
//! row, so device metadata can carry them to linked devices.
use super::book::{decode, encode};
use super::records::IncomingRequest;
use crate::account_id::AccountId;
use crate::persistence::{Persistence, PersistenceError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// How long a deleted request id stays refused.
pub(super) const TOMBSTONE_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// How long a replaced request id stays refused: only late copies of its
/// frames can still come, so the tombstones of an opener asking again stay
/// bounded.
const REPLACED_MS: u64 = 24 * 60 * 60 * 1000;
/// The most blocked openers kept; the oldest is dropped first.
const BLOCKLIST_MAX: usize = 1000;

const TOMBSTONE: &str = "tomb:";
const BLOCKED: &str = "block:";

/// A closed request: its frames are dropped until the tombstone expires,
/// 30 days after a Delete or Block and one day after a replacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Tombstone {
    deleted_ms: u64,
    #[serde(default, skip_serializing_if = "Closed::is_deleted")]
    closed: Closed,
}

/// Why a request was closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Closed {
    /// The owner deleted it or blocked its opener, or the opener withdrew
    /// it.
    #[default]
    Deleted,
    /// A newer request of its opener took its place.
    Replaced,
}

impl Closed {
    fn is_deleted(&self) -> bool {
        *self == Self::Deleted
    }
}

impl Tombstone {
    /// When the request id may be used again.
    fn expires_ms(&self) -> u64 {
        self.deleted_ms
            + match self.closed {
                Closed::Deleted => TOMBSTONE_MS,
                Closed::Replaced => REPLACED_MS,
            }
    }

    fn holds_at(&self, now: u64) -> bool {
        now < self.expires_ms()
    }
}

/// A blocked opener, by the Moss id it proved. Block on an accepted chat
/// also lists the counterpart's MLS signer in that chat, one per chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Blocked {
    blocked_ms: u64,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    mls_signers: BTreeSet<String>,
    /// The single signer of rows saved before an opener could list more;
    /// taken into `mls_signers` as the row is read.
    #[serde(default, skip_serializing)]
    mls_signer: Option<String>,
}

impl Blocked {
    fn new(blocked_ms: u64, mls_signers: impl IntoIterator<Item = String>) -> Self {
        Self {
            blocked_ms,
            mls_signers: mls_signers.into_iter().collect(),
            mls_signer: None,
        }
    }

    fn signers(self) -> impl Iterator<Item = String> {
        self.mls_signers.into_iter().chain(self.mls_signer)
    }
}

impl IncomingRequest {
    /// Whether a request that became a chat on another device has waited
    /// as long as a tombstone lasts for that chat to reach this one.
    pub fn waited_out(&self, now: u64) -> bool {
        now >= self.received_ms + TOMBSTONE_MS
    }
}

/// The owner's decisions: tombstones by request id and the blocklist by
/// Moss id.
pub(crate) struct Decisions {
    store: Arc<Persistence>,
    tombstones: BTreeMap<String, Tombstone>,
    blocked: BTreeMap<String, Blocked>,
}

impl Decisions {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            tombstones: BTreeMap::new(),
            blocked: BTreeMap::new(),
        }
    }

    /// Drops every decision from memory; the rows are gone already.
    pub fn clear(&mut self) {
        self.tombstones.clear();
        self.blocked.clear();
    }

    /// Takes a decision row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(id) = key.strip_prefix(TOMBSTONE) {
            self.tombstones.insert(id.to_string(), decode(row)?);
        } else if let Some(moss_id) = key.strip_prefix(BLOCKED) {
            let blocked: Blocked = decode(row)?;
            let blocked = Blocked::new(blocked.blocked_ms, blocked.signers());
            self.blocked.insert(moss_id.to_string(), blocked);
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether frames of this request id are dropped: it was deleted within
    /// the last 30 days or replaced within the last day.
    pub fn deleted(&self, request_id: &[u8; 16], now: u64) -> bool {
        self.tombstones
            .get(&hex::encode(request_id))
            .is_some_and(|tombstone| tombstone.holds_at(now))
    }

    /// Whether this request was deleted, blocked or withdrawn rather than
    /// replaced, which cancels an Accept it held wherever that went.
    pub fn cancels_accept(&self, request_id: &[u8; 16], now: u64) -> bool {
        self.tombstones
            .get(&hex::encode(request_id))
            .is_some_and(|tombstone| tombstone.closed == Closed::Deleted && tombstone.holds_at(now))
    }

    /// Whether requests from this account are dropped.
    pub fn blocks(&self, opener: &AccountId) -> bool {
        self.blocked.contains_key(opener.as_str())
    }

    /// The MLS signers of counterparts blocked on an accepted chat. A
    /// linked device closes its copy of each such chat.
    pub fn blocked_signers(&self) -> impl Iterator<Item = &str> {
        self.blocked
            .values()
            .flat_map(|blocked| blocked.mls_signers.iter().map(String::as_str))
    }

    /// Leaves a tombstone for a deleted request and drops expired ones.
    pub fn tombstone(&mut self, request_id: &[u8; 16], now: u64) -> Result<(), PersistenceError> {
        self.close(request_id, Closed::Deleted, now)
    }

    /// Leaves a tombstone for a request a newer one of its opener replaced.
    pub fn tombstone_replaced(
        &mut self,
        request_id: &[u8; 16],
        now: u64,
    ) -> Result<(), PersistenceError> {
        self.close(request_id, Closed::Replaced, now)
    }

    fn close(
        &mut self,
        request_id: &[u8; 16],
        closed: Closed,
        now: u64,
    ) -> Result<(), PersistenceError> {
        let tombstone = Tombstone {
            deleted_ms: now,
            closed,
        };
        self.merge_tombstone(&hex::encode(request_id), tombstone, now)
    }

    /// The tombstones still in force at `now`, by request id.
    pub(super) fn tombstones(&self, now: u64) -> impl Iterator<Item = (&String, &Tombstone)> {
        self.tombstones
            .iter()
            .filter(move |(_, tombstone)| tombstone.holds_at(now))
    }

    /// Takes a tombstone a linked device left; the later expiry wins.
    pub(super) fn merge_tombstone(
        &mut self,
        id: &str,
        tombstone: Tombstone,
        now: u64,
    ) -> Result<(), PersistenceError> {
        let expired: Vec<String> = self
            .tombstones
            .iter()
            .filter(|(_, tombstone)| !tombstone.holds_at(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.store
                .delete_contact_address_row(&format!("{TOMBSTONE}{id}"))?;
            self.tombstones.remove(&id);
        }
        let known = self.tombstones.get(id);
        if !tombstone.holds_at(now)
            || known.is_some_and(|known| known.expires_ms() >= tombstone.expires_ms())
        {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{TOMBSTONE}{id}"), &encode(&tombstone)?)?;
        self.tombstones.insert(id.to_string(), tombstone);
        Ok(())
    }

    /// Adds an opener to the blocklist, dropping the oldest entry past 1000.
    pub fn block(
        &mut self,
        opener: &AccountId,
        mls_signer: Option<String>,
        now: u64,
    ) -> Result<(), PersistenceError> {
        self.merge_blocked(opener.as_str(), Blocked::new(now, mls_signer))
    }

    /// The blocklist, by account id.
    pub(super) fn blocked(&self) -> impl Iterator<Item = (&String, &Blocked)> {
        self.blocked.iter()
    }

    /// Takes a block a linked device made: the earlier time and every known
    /// MLS signer are kept, and the list keeps its newest 1000 entries.
    pub(super) fn merge_blocked(
        &mut self,
        moss_id: &str,
        blocked: Blocked,
    ) -> Result<(), PersistenceError> {
        let known = self.blocked.get(moss_id);
        let blocked = Blocked::new(
            known.map_or(blocked.blocked_ms, |known| {
                known.blocked_ms.min(blocked.blocked_ms)
            }),
            known
                .into_iter()
                .flat_map(|known| known.mls_signers.iter().cloned())
                .chain(blocked.signers()),
        );
        if known == Some(&blocked) {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{BLOCKED}{moss_id}"), &encode(&blocked)?)?;
        self.blocked.insert(moss_id.to_string(), blocked);
        while self.blocked.len() > BLOCKLIST_MAX {
            let oldest = self
                .blocked
                .iter()
                .min_by_key(|(_, blocked)| blocked.blocked_ms)
                .map(|(moss_id, _)| moss_id.clone())
                .expect("the list is not empty");
            self.store
                .delete_contact_address_row(&format!("{BLOCKED}{oldest}"))?;
            self.blocked.remove(&oldest);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "decisions_tests.rs"]
mod tests;
