//! Where the test contact keeps itself between runs. The account and its
//! chats live in mosh-core's encrypted store under the data directory; the
//! key to that store is a file beside it, as on macOS, because a headless
//! server has no keyring that survives a reboot.

use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use mosh_core::api::contact_address::{ensure_contact_address, ContactAddressErrorKind};
use mosh_core::api::private_dm::{set_app_data_dir, set_history_dek};
use mosh_core::file_secret_store::FileSecretStore;
use mosh_core::secure_storage::SecureSecretStore;

const KEY_NAME: &str = "history-dek-v1";

/// Opens the installation in `data_dir`, creating it on the first run.
/// Must run before any other mosh-core call. A store whose key is gone
/// fails to open rather than starting over.
pub fn open(data_dir: &Path) -> Result<(), String> {
    let keys = FileSecretStore::new(data_dir);
    let key = match keys.load_secret(KEY_NAME) {
        Ok(key) => key,
        Err(_) => {
            let key: [u8; 32] = rand::random();
            keys.save_secret(KEY_NAME, &key)
                .map_err(|error| format!("history key: {error}"))?;
            key.to_vec()
        }
    };
    set_app_data_dir(data_dir.display().to_string())?;
    set_history_dek(key)
}

/// This contact's link, once the contact address is hosted. A first start
/// waits while the account syncs.
pub fn contact_link(name: &str) -> Result<String, String> {
    loop {
        match ensure_contact_address(name.to_string()) {
            Ok(link) => return Ok(link),
            Err(failure) if failure.kind == ContactAddressErrorKind::Syncing => {
                sleep(Duration::from_secs(1));
            }
            Err(failure) => return Err(failure.message),
        }
    }
}
