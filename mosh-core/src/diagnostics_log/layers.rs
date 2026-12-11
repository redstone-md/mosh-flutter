//! Lines from the app's other layers: Flutter through the bridge, the
//! Android runner through `MoshNative.log` and the iOS runner through
//! [`mosh_log_write`]. They carry transitions and errors only, under the
//! `app` kind with the layer as context, and fold their repeats.

use std::ffi::{c_char, CStr};

use super::{kinds, write_repeating, LogLevel};
use crate::api::shared_runtime::data_dir_injected;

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
/// data dir is dropped: the first write fixes where the log lives, and a
/// runner starting ahead of Flutter must not leave it in the temp dir.
pub fn write_layer(level: LogLevel, layer: &str, message: &str) {
    if data_dir_injected() {
        write_repeating(level, kinds::APP, layer, message);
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
