//! A setting kept as a plain JSON file in the config dir: the answer is not
//! a secret, and it has to be readable before the encrypted store opens.

use std::fs;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

/// The stored answer in `config_dir/name`. Absent, unreadable and malformed
/// files all read as unanswered rather than failing a launch.
pub(crate) fn load<T: DeserializeOwned>(config_dir: &Path, name: &str) -> Option<T> {
    read(config_dir, name).ok().flatten()
}

/// The stored answer, `None` when no file was ever written, and an error
/// when one is there but cannot be read or parsed, for a setting whose
/// caller must not mistake a damaged answer for none.
pub(crate) fn read<T: DeserializeOwned>(config_dir: &Path, name: &str) -> io::Result<Option<T>> {
    let raw = match fs::read(config_dir.join(name)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        raw => raw?,
    };
    serde_json::from_slice(&raw)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Writes `value` to `config_dir/name`, creating the dir.
pub(crate) fn save<T: Serialize>(config_dir: &Path, name: &str, value: &T) -> io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let body = serde_json::to_vec_pretty(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    fs::write(config_dir.join(name), body)
}
