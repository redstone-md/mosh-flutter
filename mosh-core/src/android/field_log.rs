//! The Android runner's lines in the field log (`MoshLog.kt`).
use jni::{
    errors::{Error, ThrowRuntimeExAndDefault},
    objects::{JClass, JString},
    EnvUnowned,
};

use crate::diagnostics_log::{layers::write_layer, LogLevel};

/// The dir where runner lines wait for a data dir, so they survive a process
/// that never starts Flutter (`MoshLog.holdIn`).
#[no_mangle]
pub extern "system" fn Java_app_mosh_mosh_MoshNative_holdLogsIn<'caller>(
    mut unowned: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    dir: JString<'caller>,
) {
    unowned
        .with_env(|env| -> Result<(), Error> {
            let dir = dir.mutf8_chars(env)?.to_str().into_owned();
            crate::diagnostics_log::layers::hold_in(std::path::Path::new(&dir));
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// A transition or failure from the Android runner (`MoshLog.kt`), written
/// into the field log; `level` as in `LogLevel::from_code`.
#[no_mangle]
pub extern "system" fn Java_app_mosh_mosh_MoshNative_log<'caller>(
    mut unowned: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    level: i32,
    message: JString<'caller>,
) {
    unowned
        .with_env(|env| -> Result<(), Error> {
            let message = message.mutf8_chars(env)?.to_str().into_owned();
            write_layer(LogLevel::from_code(level), "android", &message);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}
