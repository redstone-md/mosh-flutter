//! What the user's other devices told this one they hold back (ADR 0059).
//! One row, so the device ids and accounts stay inside its encrypted value.
use super::*;
use crate::account_id::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const ANSWERS_KEY: &str = "answers-v1";

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct SiblingAnswers {
    /// The roster entry that last added or removed this device. Answers
    /// given to an earlier link of it do not count.
    pub link: usize,
    /// The accounts each sibling, by device id, holds back.
    pub held: BTreeMap<String, BTreeSet<AccountId>>,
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

    /// Notes what `device_id` holds back, told to this device's `link`.
    /// Answers kept for an earlier link are dropped.
    pub(crate) fn note_sibling_answer(
        &self,
        link: usize,
        device_id: &str,
        held: BTreeSet<AccountId>,
    ) -> Result<(), PersistenceError> {
        let mut answers = self.sibling_answers()?;
        if answers.link != link {
            answers = SiblingAnswers {
                link,
                ..Default::default()
            };
        }
        if answers.held.get(device_id) == Some(&held) {
            return Ok(());
        }
        answers.held.insert(device_id.to_string(), held);
        let row =
            serde_json::to_vec(&answers).map_err(|e| PersistenceError::Json(e.to_string()))?;
        self.put(SIBLING_HOLDS, ANSWERS_KEY, &row)
    }
}
