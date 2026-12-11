//! Android's JVM/application context outlives Activities and native audio threads.
#[cfg(target_os = "android")]
pub(crate) mod media;
#[cfg(target_os = "android")]
mod transfer_execution;
use jni::{
    errors::{Error, ThrowRuntimeExAndDefault},
    objects::{JClass, JObject, JString},
    refs::{Global, Reference},
    Env, EnvUnowned, JavaVM,
};
use std::sync::{Mutex, OnceLock};

struct Application {
    _vm: JavaVM,
    _context: Global<JObject<'static>>,
}

static APPLICATION: OnceLock<Application> = OnceLock::new();
static INITIALIZING: Mutex<()> = Mutex::new(());

fn initialize(env: &mut Env<'_>, application: JObject<'_>) -> Result<(), Error> {
    let _guard = INITIALIZING
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if APPLICATION.get().is_some() {
        return Ok(());
    }
    let vm = env.get_java_vm()?;
    let context = env.new_global_ref(application)?;
    if context.is_null() {
        return Err(Error::NullPtr("Android application context"));
    }
    // SAFETY: the VM and global application reference are retained for process
    // lifetime. The mutex and private OnceLock enforce exactly one initialization,
    // before Activity startup makes native audio reachable from Dart.
    unsafe {
        ndk_context::initialize_android_context(vm.get_raw().cast(), context.as_raw().cast());
    }
    let _ = APPLICATION.set(Application {
        _vm: vm,
        _context: context,
    });
    Ok(())
}

/// Called by MoshNative with Application context, never an Activity reference.
#[no_mangle]
pub extern "system" fn Java_app_mosh_mosh_MoshNative_initialize<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    application: JObject<'caller>,
) {
    unowned_env
        .with_env(|env| initialize(env, application))
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// Android default-network callbacks request a bounded native recheck.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_app_mosh_mosh_MoshNative_notifyNetworkChanged(
    _env: EnvUnowned<'_>,
    _class: JClass<'_>,
) -> i32 {
    crate::api::background::notify_network_changed()
}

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
    use crate::diagnostics_log::{layers::write_layer, LogLevel};
    unowned
        .with_env(|env| -> Result<(), Error> {
            let message = message.mutf8_chars(env)?.to_str().into_owned();
            write_layer(LogLevel::from_code(level), "android", &message);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>();
}
