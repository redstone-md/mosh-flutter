//! The request wake handles of replaced addresses (ADR 0056, "Waking an
//! owner phone"). Each device keeps, for itself, the request wake secret of
//! every address it saw replaced, until the wake service moved that handle's
//! phones onto the current address's handle, closed phones included, and
//! retired it, so the old link wakes no phone.
use super::book::{decode, encode};
use super::generations::Generations;
use crate::persistence::{Persistence, PersistenceError};
use flutter_rust_bridge::frb;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A row of this device only; sync pages never carry it.
const QUEUED: &str = "wake-rotate:";

fn queued_key(address: &str) -> String {
    format!("{QUEUED}{address}")
}

/// A rotation for Dart to send: the handle of the request wake secret
/// `from` hands its phones to that of `to`, the current address's.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeRotation {
    pub from: String,
    pub to: String,
}

/// The request wake secrets still to be rotated, by the address they were
/// derived from.
pub(crate) struct WakeRotations {
    store: Arc<Persistence>,
    queued: BTreeMap<String, String>,
}

impl WakeRotations {
    pub fn new(store: Arc<Persistence>) -> Self {
        Self {
            store,
            queued: BTreeMap::new(),
        }
    }

    /// Takes a queued rotation row; false when `key` names none.
    pub fn load(&mut self, key: &str, row: &[u8]) -> Result<bool, PersistenceError> {
        let Some(address) = key.strip_prefix(QUEUED) else {
            return Ok(false);
        };
        self.queued.insert(address.to_string(), decode(row)?);
        Ok(true)
    }

    /// `address`, with the request wake secret `wake_secret`, was replaced:
    /// its handle is to be rotated. Only once the new address is saved.
    pub fn queue(&mut self, address: String, wake_secret: String) -> Result<(), PersistenceError> {
        self.store
            .put_contact_address_row(&queued_key(&address), &encode(&wake_secret)?)?;
        self.queued.insert(address, wake_secret);
        Ok(())
    }

    /// `address` is the current address again: its handle keeps waking.
    pub fn cancel(&mut self, address: &str) -> Result<(), PersistenceError> {
        if self.queued.remove(address).is_some() {
            self.store
                .delete_contact_address_row(&queued_key(address))?;
        }
        Ok(())
    }

    /// The rotations onto `current`, the current address and its request
    /// wake secret. Only addresses the merged address state retired are
    /// rotated, so one a merge brought back keeps its handle.
    pub fn due(&self, generations: &Generations, current: (&str, &str)) -> Vec<WakeRotation> {
        let (address, to) = current;
        self.queued
            .iter()
            .filter(|(queued, _)| queued.as_str() != address && generations.was(queued))
            .map(|(_, from)| WakeRotation {
                from: from.clone(),
                to: to.to_string(),
            })
            .collect()
    }

    /// The wake service rotated the handle of the request wake secret `from`.
    pub fn rotated(&mut self, from: &str) -> Result<(), PersistenceError> {
        let done: Vec<String> = self
            .queued
            .iter()
            .filter(|(_, queued)| queued.as_str() == from)
            .map(|(address, _)| address.clone())
            .collect();
        for address in done {
            self.cancel(&address)?;
        }
        Ok(())
    }

    /// Drops everything in memory; the rows are gone already.
    pub fn clear(&mut self) {
        self.queued.clear();
    }
}
