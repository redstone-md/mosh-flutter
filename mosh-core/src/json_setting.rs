//! A setting kept as a plain JSON file in the config dir: the answer is not
//! a secret, and it has to be readable before the encrypted store opens.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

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

/// Writes `value` to `config_dir/name`, creating the dir. The answer is
/// written beside the file and moved over it, so a reader, or a launch after
/// a crash, finds the old answer or the new one and never half a file. One
/// save at a time here, and the file beside it carries this process's id, so
/// neither another thread nor another process writes into it.
pub(crate) fn save<T: Serialize>(config_dir: &Path, name: &str, value: &T) -> io::Result<()> {
    static SAVING: Mutex<()> = Mutex::new(());
    let body = serde_json::to_vec_pretty(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(config_dir)?;
    let written = config_dir.join(format!("{name}.{}.new", std::process::id()));
    fs::write(&written, body)?;
    fs::rename(written, config_dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mosh-json-setting-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_latest_save_is_what_is_read_and_nothing_else_is_left() {
        let dir = scratch("latest");
        save(&dir, "answer.json", &vec![1u8; 4096]).expect("first save");
        save(&dir, "answer.json", &vec![2u8]).expect("second save");
        assert_eq!(read::<Vec<u8>>(&dir, "answer.json").unwrap(), Some(vec![2]));
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(files, ["answer.json"], "a save leaves only its file");
    }

    // A reader that opened the file before a save keeps the whole old
    // answer: the save puts a new file in its place and never empties the
    // one being read. Unix only, where an open file outlives its name.
    #[cfg(unix)]
    #[test]
    fn a_save_never_empties_the_file_a_reader_holds() {
        use std::io::Read;

        let dir = scratch("reader");
        save(&dir, "answer.json", &"old".to_string()).expect("first save");
        let mut held = fs::File::open(dir.join("answer.json")).unwrap();
        save(&dir, "answer.json", &"new".to_string()).expect("second save");

        let mut seen = String::new();
        held.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "\"old\"", "the save wrote into the file being read");
        assert_eq!(
            read::<String>(&dir, "answer.json").unwrap().as_deref(),
            Some("new")
        );
    }
}
