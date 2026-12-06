//! What the user's other devices told this one they hold back, and what
//! this one last told them (ADR 0059). Each is one row, so the device ids
//! and accounts stay inside its encrypted value.
use super::*;
use crate::account_id::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const ANSWERS_KEY: &str = "answers-v1";
const OWN_KEY: &str = "own-v1";

/// The contacts one device holds back, numbered by that device: a later
/// set always carries a higher counter.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HeldSet {
    pub counter: u64,
    pub accounts: BTreeSet<AccountId>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct SiblingAnswers {
    /// The roster entry that last added or removed this device. Answers
    /// given to an earlier link of it do not count.
    pub link: usize,
    /// What each sibling, by device id, holds back.
    pub held: BTreeMap<String, HeldSet>,
}

fn json_error(error: serde_json::Error) -> PersistenceError {
    PersistenceError::Json(error.to_string())
}

impl Persistence {
    /// The stored answers. A row that does not read holds none: the
    /// device then waits for its siblings again.
    pub(crate) fn sibling_answers(&self) -> Result<SiblingAnswers, PersistenceError> {
        let row = self.get(SIBLING_HOLDS, ANSWERS_KEY)?;
        Ok(row
            .and_then(|row| serde_json::from_slice(&row).ok())
            .unwrap_or_default())
    }

    /// Notes what `device_id` holds back, told to this device's `link`,
    /// unless a set it numbered higher is kept already. Answers kept for an
    /// earlier link are dropped. Returns the counter kept.
    pub(crate) fn note_sibling_answer(
        &self,
        link: usize,
        device_id: &str,
        held: HeldSet,
    ) -> Result<u64, PersistenceError> {
        let mut answers = self.sibling_answers()?;
        if answers.link != link {
            answers = SiblingAnswers {
                link,
                ..Default::default()
            };
        }
        if let Some(kept) = answers.held.get(device_id) {
            if kept.counter >= held.counter {
                return Ok(kept.counter);
            }
        }
        let counter = held.counter;
        answers.held.insert(device_id.to_string(), held);
        let row = serde_json::to_vec(&answers).map_err(json_error)?;
        self.put(SIBLING_HOLDS, ANSWERS_KEY, &row)?;
        Ok(counter)
    }

    /// What this device last told its siblings it holds back. A row that
    /// does not read reads as nothing told yet; the next set is numbered
    /// from the clock, so it still outnumbers what siblings kept.
    pub(crate) fn own_holds(&self) -> Result<HeldSet, PersistenceError> {
        let row = self.get(SIBLING_HOLDS, OWN_KEY)?;
        Ok(row
            .and_then(|row| serde_json::from_slice(&row).ok())
            .unwrap_or_default())
    }

    pub(crate) fn note_own_holds(&self, held: &HeldSet) -> Result<(), PersistenceError> {
        let row = serde_json::to_vec(held).map_err(json_error)?;
        self.put(SIBLING_HOLDS, OWN_KEY, &row)
    }
}
