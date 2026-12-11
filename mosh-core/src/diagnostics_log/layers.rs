//! Lines from the app's other layers: Flutter through the bridge, the
//! Android runner through `MoshNative.log` and the iOS runner through
//! [`mosh_log_write`]. They carry transitions and errors only, under the
//! `app` kind with the layer as context, and fold their repeats.

use std::ffi::{c_char, CStr};
use std::sync::Mutex;

use super::timestamp::{iso8601_utc, now_unix_secs};
use super::{kinds, write_repeating, LogLevel};
use crate::api::shared_runtime::data_dir_injected;

/// Lines held until the app names its data dir; past this, new ones drop.
const HELD_LINES: usize = 64;

/// One line a runner wrote before the data dir was known.
struct Held {
    level: LogLevel,
    layer: String,
    message: String,
    at: String,
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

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
    let lines = std::mem::take(&mut *held());
    for line in lines {
        let message = format!("{} (held from {})", line.message, line.at);
        write_repeating(line.level, kinds::APP, &line.layer, &message);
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
}

/// Writes one line from `layer`. A line written before the app named its
/// data dir is held until it does: the first write fixes where the log
/// lives, and a runner starting ahead of Flutter, as a wake push does on
/// Android, must not leave the log in the temp dir.
pub fn write_layer(level: LogLevel, layer: &str, message: &str) {
    if !data_dir_injected() {
        hold(
            &mut held(),
            level,
            layer,
            message,
            iso8601_utc(now_unix_secs()),
        );
        return;
    }
    release_held();
    write_repeating(level, kinds::APP, layer, message);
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
}
