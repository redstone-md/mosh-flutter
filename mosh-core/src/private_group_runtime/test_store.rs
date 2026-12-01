//! The store a group, channel or deletion test opens.

use std::path::Path;

use crate::persistence::Persistence;

/// The key of every store [`open_test_store`] opens.
pub(crate) const TEST_DEK: [u8; 32] = [57; 32];

/// Open the store at `path` under [`TEST_DEK`], creating it when the file is
/// missing. A restart reopens the same file as it was.
pub(crate) fn open_test_store(path: &Path) -> Persistence {
    Persistence::open_with_dek(path, TEST_DEK).expect("test store should open")
}
