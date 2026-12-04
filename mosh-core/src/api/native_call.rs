//! Desktop call controls and presentation; no media keys cross this bridge.
pub use crate::native_call::types::{Device, Snapshot, Surface};
use crate::native_call::{types::Choices, Hub, Texture};
use flutter_rust_bridge::frb;
use std::sync::{Arc, OnceLock};

static HUB: OnceLock<Arc<Hub>> = OnceLock::new();

/// Inventory only: does not prepare a call or open a capture stream.
pub fn list_cameras() -> Result<Vec<Device>, String> {
    crate::native_call::list_cameras()
}

#[frb(sync)]
pub fn default_camera_id() -> Option<String> {
    crate::audio_devices::load(&super::shared_runtime::resolved_data_dir()).camera_device_id
}

#[frb(sync)]
pub fn set_default_camera(camera_id: Option<String>) -> Result<(), String> {
    let directory = super::shared_runtime::resolved_data_dir();
    crate::audio_devices::update(&directory, |settings| settings.camera_device_id = camera_id)
        .map_err(|error| format!("camera preference save: {error}"))
}

/// Whether the call camera is shown and sent mirrored.
#[frb(sync)]
pub fn mirror_video() -> bool {
    crate::audio_devices::load(&super::shared_runtime::resolved_data_dir()).mirrors_video()
}

/// Saves whether the camera is mirrored; a running call follows at once.
#[frb(sync)]
pub fn set_mirror_video(mirrored: bool) -> Result<(), String> {
    let directory = super::shared_runtime::resolved_data_dir();
    crate::audio_devices::update(&directory, |settings| settings.set_mirror_video(mirrored))
        .map_err(|error| format!("mirror preference save: {error}"))?;
    HUB.get().map_or(Ok(()), |hub| hub.mirror(mirrored))
}

pub fn prepare(
    session_id: String,
    call_id: String,
    microphone: bool,
    camera: bool,
) -> Result<(), String> {
    let directory = super::shared_runtime::resolved_data_dir();
    let settings = crate::audio_devices::load(&directory);
    let mirror = settings.mirrors_video();
    let choices = Choices {
        microphone,
        microphone_allowed: false,
        camera,
        input: settings.input_device_id,
        output: settings.output_device_id,
        camera_id: settings.camera_device_id,
    };
    let hub = super::private_dm::ensure_runtime()
        .map_err(|error| error.to_string())?
        .prepare_native_call(&session_id, &call_id, choices, mirror)?;
    // A switch toggled while the first call was prepared found no hub to
    // tell, so the hub takes the saved setting again once it is published.
    HUB.get_or_init(|| hub)
        .mirror(crate::audio_devices::load(&directory).mirrors_video())
}

// Bridge fields stay explicit; the native owner receives one Choices value.
/// Only explicit camera selection updates its ID; other controls preserve the
/// owner's choice after asynchronous default resolution.
#[allow(clippy::too_many_arguments)]
pub fn set_choices(
    session_id: String,
    call_id: String,
    microphone: bool,
    microphone_allowed: bool,
    camera: bool,
    input: Option<String>,
    output: Option<String>,
    camera_id: Option<String>,
    camera_selection: bool,
) -> Result<(), String> {
    hub()?.choices(
        &session_id,
        &call_id,
        Choices {
            microphone,
            microphone_allowed,
            camera,
            input,
            output,
            camera_id,
        },
        camera_selection,
    )
}

/// The user agreed to go direct in an anonymous call, which shows the
/// counterpart this device's IP (MOSH-179). It goes direct once the
/// counterpart's user agrees too.
pub fn call_directly(session_id: String, call_id: String) -> Result<(), String> {
    super::private_dm::ensure_runtime()
        .map_err(|error| error.to_string())?
        .call_directly(&session_id, &call_id)
}

pub fn snapshot(session_id: String, call_id: String) -> Result<Option<Snapshot>, String> {
    Ok(hub()?.snapshot(&session_id, &call_id))
}

/// The call view's video surfaces in device pixels. Frames of every call
/// leave at most at these sizes; the encoder still takes the full camera.
pub fn show_video_at(local: Surface, remote: Surface) -> Result<(), String> {
    hub()?.show_at(local, remote)
}

/// The main window's video textures, as the addresses its platform plugin
/// handed out, or zero for none. Rust writes the frames of every call
/// straight into them.
pub fn show_video_in(local: i64, remote: i64) -> Result<(), String> {
    // SAFETY: the plugin keeps what it hands out for the process's life.
    let textures = unsafe { (Texture::at(local), Texture::at(remote)) };
    hub()?.show_in(textures.0, textures.1)
}

fn hub() -> Result<&'static Arc<Hub>, String> {
    HUB.get()
        .ok_or_else(|| "native call is not prepared".into())
}
