//! A test's own store, started from a copy of one empty store per process.
//!
//! Creating a store lays out every table and syncs it: 75 to 175 ms in a test
//! build. Copying the bytes of one already created and opening the copy takes
//! about 6 ms, and each test still gets a file of its own.

use std::path::Path;
use std::sync::OnceLock;

use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;

/// The key of every store [`open_test_store`] opens.
pub(crate) const TEST_DEK: [u8; 32] = [57; 32];

/// Open the store at `path` under [`TEST_DEK`], starting an empty one there
/// first when the file is missing. A restart reopens the same file as it was.
pub(crate) fn open_test_store(path: &Path) -> Persistence {
    if !path.exists() {
        std::fs::write(path, empty_store()).expect("test store should be copied");
    }
    Persistence::open_with_dek(path, TEST_DEK).expect("test store should open")
}

fn empty_store() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let directory = TempDirectory::new("mosh-test-store-template");
        let path = directory.path().join("store.redb");
        drop(Persistence::open_with_dek(&path, TEST_DEK).expect("template store should open"));
        std::fs::read(&path).expect("template store should be read")
    })
}
