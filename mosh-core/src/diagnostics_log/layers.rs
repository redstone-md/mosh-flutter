//! Lines from the app's other layers: Flutter through the bridge, the
//! Android runner through `MoshNative.log` and the iOS runner through
//! [`mosh_log_write`]. They carry transitions and errors only, under the
//! `app` kind with the layer as context, and fold their repeats.

use std::ffi::{c_char, CStr};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::timestamp::{iso8601_utc, now_unix_secs};
use super::{kinds, write_repeating, LogLevel};
use crate::api::shared_runtime::data_dir_injected;

/// Lines held until the app names its data dir; past this, new ones drop.
const HELD_LINES: usize = 64;

/// One line a runner wrote before the data dir was known.
#[derive(PartialEq)]
struct Held {
    level: LogLevel,
    layer: String,
    message: String,
    at: String,
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// Where held lines also go when the runner named a place for them, so a
/// process that ends before Flutter starts (a refused wake push) leaves
/// them for the next one.
static SPOOL: OnceLock<PathBuf> = OnceLock::new();

/// The spool's file name inside the runner's dir.
const SPOOL_FILE: &str = "mosh-log-held.tsv";

/// Lets held lines outlive the process: they are kept in `dir` until a
/// process with a data dir writes them. Only the first call counts.
pub fn hold_in(dir: &Path) {
    if SPOOL.set(dir.join(SPOOL_FILE)).is_ok() && data_dir_injected() {
        release_held();
    }
}

fn held() -> std::sync::MutexGuard<'static, Vec<Held>> {
    HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps a line for later, the oldest [`HELD_LINES`] at most.
fn hold(lines: &mut Vec<Held>, level: LogLevel, layer: &str, message: &str, at: String) {
    if lines.len() < HELD_LINES {
        lines.push(Held {
            level,
            layer: layer.to_owned(),
            message: message.to_owned(),
            at,
        });
    }
}

/// Writes the lines held before the data dir was known, each with when it
/// happened. Called once the dir is set, and by every later line.
pub(crate) fn release_held() {
    // Held for the whole release, so two releases never write a line twice.
    let mut memory = held();
    let mut lines = std::mem::take(&mut *memory);
    let spool = SPOOL.get();
    if let Some(Ok(text)) = spool.map(std::fs::read_to_string) {
        // The spool holds earlier processes' lines and most of this one's;
        // a line it failed to take is still in memory.
        let mut spooled: Vec<Held> = text.lines().filter_map(Held::parse).collect();
        lines.retain(|line| !spooled.contains(line));
        spooled.append(&mut lines);
        lines = spooled;
    }
    for line in lines {
        let message = format!("{} (held from {})", line.message, line.at);
        write_repeating(line.level, kinds::APP, &line.layer, &message);
    }
    // Removed once written, so a process that stops mid-release keeps them.
    if let Some(spool) = spool {
        let _ = std::fs::remove_file(spool);
    }
}

impl LogLevel {
    /// The level a native runner passes as a number: 0 error, 1 warn, any
    /// other info.
    pub(crate) fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Error,
            1 => Self::Warn,
            _ => Self::Info,
        }
    }

    fn code(self) -> i32 {
        match self {
            Self::Error => 0,
            Self::Warn => 1,
            Self::Info => 2,
        }
    }
}

/// Writes one line from `layer`. A line written before the app named its
/// data dir is held until it does: the first write fixes where the log
/// lives, and a runner starting ahead of Flutter, as a wake push does on
/// Android, must not leave the log in the temp dir.
pub fn write_layer(level: LogLevel, layer: &str, message: &str) {
    {
        let mut lines = held();
        // Checked under the lock `release_held` takes, so no line is held
        // after the last release.
        if !data_dir_injected() {
            let at = iso8601_utc(now_unix_secs());
            if let Some(spool) = SPOOL.get() {
                spool_line(spool, level, layer, message, &at);
            }
            hold(&mut lines, level, layer, message, at);
            return;
        }
    }
    release_held();
    write_repeating(level, kinds::APP, layer, message);
}

/// Appends one held line to the spool, up to [`HELD_LINES`] of them.
fn spool_line(spool: &Path, level: LogLevel, layer: &str, message: &str, at: &str) {
    let kept = std::fs::read_to_string(spool).map_or(0, |text| text.lines().count());
    if kept >= HELD_LINES {
        return;
    }
    let line = Held {
        level,
        layer: layer.to_owned(),
        message: message.to_owned(),
        at: at.to_owned(),
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(spool)
    {
        let _ = writeln!(file, "{}", line.to_spool());
    }
}

impl Held {
    /// `level<TAB>at<TAB>layer<TAB>message`, the message on one line.
    fn to_spool(&self) -> String {
        let message = self.message.replace(['\t', '\n', '\r'], " ");
        format!(
            "{}\t{}\t{}\t{message}",
            self.level.code(),
            self.at,
            self.layer
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(4, '\t');
        let level = LogLevel::from_code(fields.next()?.parse().ok()?);
        let at = fields.next()?.to_owned();
        let layer = fields.next()?.to_owned();
        let message = fields.next()?.to_owned();
        Some(Self {
            level,
            layer,
            message,
            at,
        })
    }
}

/// The C entry for runners without a JVM (iOS): `level` as in
/// [`LogLevel::from_code`], both strings NUL-terminated UTF-8 that stay
/// readable for the call. Null strings are ignored.
///
/// # Safety
/// `layer` and `message` are null or valid NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn mosh_log_write(level: i32, layer: *const c_char, message: *const c_char) {
    if layer.is_null() || message.is_null() {
        return;
    }
    // SAFETY: the caller passes readable NUL-terminated strings (see above).
    let (layer, message) = unsafe { (CStr::from_ptr(layer), CStr::from_ptr(message)) };
    write_layer(
        LogLevel::from_code(level),
        &layer.to_string_lossy(),
        &message.to_string_lossy(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_before_the_data_dir_are_held_up_to_a_bound() {
        let mut lines = Vec::new();
        for n in 0..HELD_LINES + 5 {
            let at = format!("2026-12-11T15:00:{n:02}Z");
            hold(
                &mut lines,
                LogLevel::Warn,
                "android",
                &format!("wake {n}"),
                at,
            );
        }
        assert_eq!(lines.len(), HELD_LINES);
        assert_eq!(lines[0].message, "wake 0", "the oldest are kept");
        assert_eq!(lines[0].at, "2026-12-11T15:00:00Z");
    }

    #[test]
    fn a_spooled_line_reads_back_whole() {
        let line = Held {
            level: LogLevel::Warn,
            layer: "android".into(),
            message: "MoshWake: refused\tagain\n".into(),
            at: "2026-12-11T15:00:00Z".into(),
        };
        let back = Held::parse(&line.to_spool()).unwrap();
        assert!(matches!(back.level, LogLevel::Warn));
        assert_eq!(back.layer, "android");
        assert_eq!(back.message, "MoshWake: refused again ");
        assert_eq!(back.at, "2026-12-11T15:00:00Z");
    }
}
