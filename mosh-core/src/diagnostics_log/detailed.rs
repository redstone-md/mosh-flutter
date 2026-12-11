//! Detailed diagnostics: a switch, off by default, under which calls and the
//! network write their measurements once a second. Off, the log keeps to
//! transitions and errors.
//!
//! A plain JSON file in the data dir like the other early settings. It is
//! read once the app has named its data dir, so an early read cannot cache
//! the answer of the temp dir.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{kinds, write, LogLevel};
use crate::api::shared_runtime::{data_dir_injected, resolved_data_dir};
use crate::json_setting;

const FILE_NAME: &str = "field-log.json";

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    detailed: bool,
}

/// The stored answer, cached after the first read.
static DETAILED: OnceLock<AtomicBool> = OnceLock::new();

/// How many times the switch went on in this process, so a sampler can tell
/// a new capture from the one it was writing.
static TURNED_ON: AtomicU64 = AtomicU64::new(0);

/// Changes each time detailed diagnostics are switched on.
pub fn capture() -> u64 {
    TURNED_ON.load(Ordering::Relaxed)
}

/// Whether detailed diagnostics are on. Off until the data dir is known.
pub fn enabled() -> bool {
    data_dir_injected() && cached().load(Ordering::Relaxed)
}

/// Turns detailed diagnostics on or off and notes the change in the log.
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    save(&resolved_data_dir(), enabled)?;
    if cached().swap(enabled, Ordering::Relaxed) != enabled {
        if enabled {
            TURNED_ON.fetch_add(1, Ordering::Relaxed);
        }
        let state = if enabled { "on" } else { "off" };
        write(
            LogLevel::Info,
            kinds::DIAGNOSTICS,
            "",
            &format!("detailed diagnostics {state}"),
        );
    }
    Ok(())
}

/// [`write`] for a line only detailed diagnostics keep.
pub fn write_detailed(kind: &str, context_id: &str, message: &str) {
    if enabled() {
        write(LogLevel::Info, kind, context_id, message);
    }
}

fn cached() -> &'static AtomicBool {
    DETAILED.get_or_init(|| AtomicBool::new(load(&resolved_data_dir())))
}

/// Absent, unreadable and malformed files all read as off, the default.
fn load(dir: &Path) -> bool {
    json_setting::load::<Stored>(dir, FILE_NAME).is_some_and(|stored| stored.detailed)
}

fn save(dir: &Path, detailed: bool) -> io::Result<()> {
    json_setting::save(dir, FILE_NAME, &Stored { detailed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mosh-detailed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_switch_is_off_by_default_and_keeps_its_answer() {
        let dir = scratch("kept");
        assert!(!load(&dir));
        save(&dir, true).unwrap();
        assert!(load(&dir));
        save(&dir, false).unwrap();
        assert!(!load(&dir));
    }

    #[test]
    fn a_damaged_file_reads_as_off() {
        let dir = scratch("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE_NAME), b"{detailed").unwrap();
        assert!(!load(&dir));
    }
}
