//! The owner's lasting decisions in the `contact_address` table (ADR 0056):
//! tombstones of deleted requests and the account blocklist. Each is one
//! row, so device metadata can carry them to linked devices.
use super::book::{decode, encode, AddressBook};
use super::records::IncomingRequest;
use crate::persistence::PersistenceError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How long a deleted request id stays refused.
const TOMBSTONE_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// The most blocked openers kept; the oldest is dropped first.
const BLOCKLIST_MAX: usize = 1000;

const TOMBSTONE: &str = "tomb:";
const BLOCKED: &str = "block:";

/// A deleted request: its frames are dropped until `deleted_ms` is 30 days
/// old.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Tombstone {
    deleted_ms: u64,
}

/// A blocked opener, by the Moss id it proved. Block on an accepted chat
/// also lists the counterpart's MLS signer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Blocked {
    blocked_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mls_signer: Option<String>,
}

impl IncomingRequest {
    /// Whether a request that became a chat on another device has waited
    /// as long as a tombstone lasts for that chat to reach this one.
    pub fn waited_out(&self, now: u64) -> bool {
        now >= self.received_ms + TOMBSTONE_MS
    }
}

#[derive(Default)]
pub(super) struct Decisions {
    tombstones: BTreeMap<String, Tombstone>,
    blocked: BTreeMap<String, Blocked>,
}

impl Decisions {
    /// Takes a decision row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        if let Some(id) = key.strip_prefix(TOMBSTONE) {
            self.tombstones.insert(id.to_string(), decode(row)?);
        } else if let Some(moss_id) = key.strip_prefix(BLOCKED) {
            self.blocked.insert(moss_id.to_string(), decode(row)?);
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}

impl AddressBook {
    /// Whether frames of this request id are dropped: it was deleted within
    /// the last 30 days.
    pub fn deleted(&self, request_id: &[u8; 16], now: u64) -> bool {
        self.decisions
            .tombstones
            .get(&hex::encode(request_id))
            .is_some_and(|tombstone| now < tombstone.deleted_ms + TOMBSTONE_MS)
    }

    /// Whether requests from this Moss id are dropped.
    pub fn blocks(&self, moss_id: &str) -> bool {
        self.decisions.blocked.contains_key(moss_id)
    }

    /// Whether this MLS signer was blocked on an accepted chat. Only the
    /// stored row matters so far: linked devices receive it (MOSH-165).
    #[cfg(test)]
    pub fn blocks_signer(&self, signer: &str) -> bool {
        self.decisions
            .blocked
            .values()
            .any(|blocked| blocked.mls_signer.as_deref() == Some(signer))
    }

    /// Leaves a tombstone for a deleted request and drops expired ones.
    pub fn tombstone(&mut self, request_id: &[u8; 16], now: u64) -> Result<(), PersistenceError> {
        self.merge_tombstone(&hex::encode(request_id), Tombstone { deleted_ms: now }, now)
    }

    /// The tombstones still in force at `now`, by request id.
    pub(super) fn tombstones(&self, now: u64) -> impl Iterator<Item = (&String, &Tombstone)> {
        self.decisions
            .tombstones
            .iter()
            .filter(move |(_, tombstone)| now < tombstone.deleted_ms + TOMBSTONE_MS)
    }

    /// Takes a tombstone a linked device left; the later deletion time wins.
    pub(super) fn merge_tombstone(
        &mut self,
        id: &str,
        tombstone: Tombstone,
        now: u64,
    ) -> Result<(), PersistenceError> {
        let expired: Vec<String> = self
            .decisions
            .tombstones
            .iter()
            .filter(|(_, tombstone)| now >= tombstone.deleted_ms + TOMBSTONE_MS)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.store
                .delete_contact_address_row(&format!("{TOMBSTONE}{id}"))?;
            self.decisions.tombstones.remove(&id);
        }
        let known = self.decisions.tombstones.get(id);
        if now >= tombstone.deleted_ms + TOMBSTONE_MS
            || known.is_some_and(|known| known.deleted_ms >= tombstone.deleted_ms)
        {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{TOMBSTONE}{id}"), &encode(&tombstone)?)?;
        self.decisions.tombstones.insert(id.to_string(), tombstone);
        Ok(())
    }

    /// Adds an opener to the blocklist, dropping the oldest entry past 1000.
    pub fn block(
        &mut self,
        moss_id: &str,
        mls_signer: Option<String>,
        now: u64,
    ) -> Result<(), PersistenceError> {
        self.merge_blocked(
            moss_id,
            Blocked {
                blocked_ms: now,
                mls_signer,
            },
        )
    }

    /// The blocklist, by Moss id.
    pub(super) fn blocked(&self) -> impl Iterator<Item = (&String, &Blocked)> {
        self.decisions.blocked.iter()
    }

    /// Takes a block a linked device made: the earlier time and any known
    /// MLS signer are kept, and the list keeps its newest 1000 entries.
    pub(super) fn merge_blocked(
        &mut self,
        moss_id: &str,
        blocked: Blocked,
    ) -> Result<(), PersistenceError> {
        let known = self.decisions.blocked.get(moss_id);
        let blocked = Blocked {
            blocked_ms: known.map_or(blocked.blocked_ms, |known| {
                known.blocked_ms.min(blocked.blocked_ms)
            }),
            mls_signer: known
                .and_then(|known| known.mls_signer.clone())
                .or(blocked.mls_signer),
        };
        if known == Some(&blocked) {
            return Ok(());
        }
        self.store
            .put_contact_address_row(&format!("{BLOCKED}{moss_id}"), &encode(&blocked)?)?;
        self.decisions.blocked.insert(moss_id.to_string(), blocked);
        while self.decisions.blocked.len() > BLOCKLIST_MAX {
            let oldest = self
                .decisions
                .blocked
                .iter()
                .min_by_key(|(_, blocked)| blocked.blocked_ms)
                .map(|(moss_id, _)| moss_id.clone())
                .expect("the list is not empty");
            self.store
                .delete_contact_address_row(&format!("{BLOCKED}{oldest}"))?;
            self.decisions.blocked.remove(&oldest);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "decisions_tests.rs"]
mod tests;
