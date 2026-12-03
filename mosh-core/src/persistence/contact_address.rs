//! Rows of the contact address module (ADR 0056); it alone reads them.
use super::*;

impl Persistence {
    pub(crate) fn contact_address_rows(&self) -> Result<Vec<(String, Vec<u8>)>, PersistenceError> {
        self.list_rows(CONTACT_ADDRESS)
    }

    pub(crate) fn put_contact_address_row(
        &self,
        key: &str,
        record: &[u8],
    ) -> Result<(), PersistenceError> {
        self.put(CONTACT_ADDRESS, key, record)
    }

    /// Deletes a row and, for a request's row, its background alert.
    pub(crate) fn delete_contact_address_row(&self, key: &str) -> Result<(), PersistenceError> {
        self.write(|tx| {
            Self::forget_request_alert(tx, key)?;
            Self::update_row(tx, CONTACT_ADDRESS, key, None)
        })
    }

    /// Puts the row at `key` and deletes the one at `replaced`, with its
    /// alert, in one transaction: a crash keeps one of the two, never both.
    pub(crate) fn replace_contact_address_row(
        &self,
        replaced: &str,
        key: &str,
        record: &[u8],
    ) -> Result<(), PersistenceError> {
        let blob = encrypt_blob(&self.dek, record)?;
        self.write(|tx| {
            Self::update_row(tx, CONTACT_ADDRESS, key, Some(&blob))?;
            Self::forget_request_alert(tx, replaced)?;
            Self::update_row(tx, CONTACT_ADDRESS, replaced, None)
        })
    }
}
