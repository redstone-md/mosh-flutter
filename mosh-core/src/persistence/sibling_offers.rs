//! The own devices that told this one, newly linked, that they offered it
//! every chat they hold (ADR 0059). One row, so the device ids stay inside
//! its encrypted value.
use super::*;
use std::collections::BTreeSet;

const OFFERED_KEY: &str = "offered-v1";

impl Persistence {
    /// The siblings that offered every chat. A row that does not read
    /// counts none: the device then waits for its siblings again.
    pub(crate) fn siblings_offered(&self) -> Result<BTreeSet<String>, PersistenceError> {
        let row = self.get(SIBLING_OFFERS, OFFERED_KEY)?;
        Ok(row
            .and_then(|row| serde_json::from_slice(&row).ok())
            .unwrap_or_default())
    }

    pub(crate) fn note_sibling_offered(&self, device_id: &str) -> Result<(), PersistenceError> {
        let mut offered = self.siblings_offered()?;
        if !offered.insert(device_id.to_string()) {
            return Ok(());
        }
        let row = serde_json::to_vec(&offered).expect("a set of strings encodes");
        self.put(SIBLING_OFFERS, OFFERED_KEY, &row)
    }
}
