//! Where the test contact keeps itself between runs. The account and its
//! chats live in mosh-core's encrypted store under the data directory; the
//! key to that store is a file beside it, because a headless server has no
//! keyring that survives a reboot.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use mosh_core::api::contact_address::{ensure_contact_address, ContactAddressErrorKind};
use mosh_core::api::private_dm::{set_app_data_dir, set_history_dek};

const KEY_FILE: &str = "history.key";
const KEY_BYTES: usize = 32;

/// Opens the installation in `data_dir`, creating it on the first run.
/// Must run before any other mosh-core call.
pub fn open(data_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| format!("data directory: {error}"))?;
    let key = history_key(&data_dir.join(KEY_FILE))?;
    set_app_data_dir(data_dir.display().to_string())?;
    set_history_dek(key)
}

/// The store's key: read back, or drawn once and written owner-only.
fn history_key(path: &Path) -> Result<Vec<u8>, String> {
    if let Ok(key) = fs::read(path) {
        return match key.len() {
            KEY_BYTES => Ok(key),
            length => Err(format!(
                "{} holds {length} bytes, not {KEY_BYTES}",
                path.display()
            )),
        };
    }
    let key: [u8; KEY_BYTES] = rand::random();
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(&key))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(key.to_vec())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_drawn_once_and_read_back() {
        let dir = std::env::temp_dir().join(format!("mosh-echo-key-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(KEY_FILE);

        let first = history_key(&path).unwrap();
        let again = history_key(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(first, again);
        assert_eq!(first.len(), KEY_BYTES);
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
            0o600
        );
    }
}
