//! Default media devices: microphone, speaker and desktop camera.
//! One app-level answer, deliberately a
//! plain JSON file in the data dir like the read-receipts toggle: not a
//! secret, and readable on a launch where the encrypted store is slow.
//!
//! `None` means "system default" — the unset state and the explicit
//! reset are the same thing, so only a real pick persists. Unknown ids
//! (a device unplugged between runs) are tolerated by the CALLERS, not
//! here: a stale id is a valid stored answer whose resolution at use time
//! falls back to the default device.

use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use cpal::traits::HostTrait;
use cpal::{default_host, Device, DeviceId, Host};
use serde::{Deserialize, Serialize};

use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

const FILE_NAME: &str = "audio-devices.json";

/// Device IDs from record (input), cpal (output), and the native capture helper
/// (camera). Each is optional; only explicit picks persist. Keep the historical
/// filename so existing audio preferences need no migration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevicesSetting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_device_id: Option<String>,
    /// Whether the call camera is shown and sent mirrored; `None` is the
    /// default, mirrored ([`Self::mirrors_video`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_video: Option<bool>,
}

impl AudioDevicesSetting {
    pub fn mirrors_video(&self) -> bool {
        self.mirror_video.unwrap_or(true)
    }

    /// Only turning mirroring off persists; on is the default.
    pub fn set_mirror_video(&mut self, mirrored: bool) {
        self.mirror_video = (!mirrored).then_some(false);
    }
}

pub fn setting_path(config_dir: &Path) -> PathBuf {
    config_dir.join(FILE_NAME)
}

/// Reads the stored picks. Absent, unreadable and malformed all mean
/// "system default" rather than a failed launch over a config file.
pub fn load(config_dir: &Path) -> AudioDevicesSetting {
    let raw = match fs::read(setting_path(config_dir)) {
        Ok(raw) => raw,
        Err(_) => return AudioDevicesSetting::default(),
    };
    serde_json::from_slice(&raw).unwrap_or_default()
}

/// Writes the picks down. `None` fields do not persist as keys, so a
/// reset-to-default shrinks the file rather than storing a stale null.
pub fn save(config_dir: &Path, setting: &AudioDevicesSetting) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let body = serde_json::to_vec_pretty(setting)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    fs::write(setting_path(config_dir), body)
}

/// Changes the stored choices in one read and write; the rest stay.
pub fn update(
    config_dir: &Path,
    change: impl FnOnce(&mut AudioDevicesSetting),
) -> std::io::Result<()> {
    let mut setting = load(config_dir);
    change(&mut setting);
    save(config_dir, &setting)
}

/// The error callback for every output stream.
pub fn log_stream_error(context: &str, error: &cpal::Error) {
    let level = stream_error_level(error, cfg!(target_os = "ios"));
    let what = match level {
        LogLevel::Info => "rerouted",
        _ => "error",
    };
    dlog::write(
        level,
        kinds::VOICE,
        context,
        &format!("cpal stream {what}: {error:?}"),
    );
}

/// cpal reports a default-device switch as `DeviceChanged` after it has
/// already moved the stream to the new device. On iOS it reports an audio
/// session route change, as when a call sets the session up while the
/// ringtone plays, as `StreamInvalidated`; cpal does not stop the stream
/// for it. Both are notes, not failures.
fn stream_error_level(error: &cpal::Error, ios: bool) -> LogLevel {
    match error.kind() {
        cpal::ErrorKind::DeviceChanged => LogLevel::Info,
        cpal::ErrorKind::StreamInvalidated if ios && error.message() == Some(IOS_ROUTE_CHANGED) => {
            LogLevel::Info
        }
        _ => LogLevel::Error,
    }
}

/// cpal's message for an iOS route change (`session_event_manager.rs`).
const IOS_ROUTE_CHANGED: &str = "Audio route changed";

/// Resolves the stored output pick to a cpal device for a stream start
/// (playback, ringtone). Order: an explicit pick that matches a live
/// device wins; a pick that fails to parse or no longer exists logs and
/// falls back to the default device; `None` (or an empty string) goes
/// straight to the default. The fallback is the designed behavior, not an
/// error — a device unplugged between runs must never break a call or a
/// ringtone.
///
/// Lives HERE, not in `api::audio_devices`: the frb scanner mirrors every
/// public fn in an `api::` module, and a cpal `Device` is not a
/// bridgeable type. The two stream starts in `api::voice_call_*` call it
/// directly.
pub fn resolve_output_device(stored_id: Option<&str>) -> Result<Device, String> {
    let host = default_host();
    match resolve_decision(stored_id) {
        Decision::Default => default_output(&host),
        Decision::ByParsedId(id) => {
            // A parsed-but-missing id is a stale pick, not an error.
            host.device_by_id(&id).map(Ok).unwrap_or_else(|| {
                log_fallback(&format!(
                    "stored output device not found ({}); using default",
                    id
                ));
                default_output(&host)
            })
        }
        Decision::Unreadable(raw) => {
            log_fallback(&format!(
                "stored output device id unreadable ({raw}); using default"
            ));
            default_output(&host)
        }
    }
}

/// What to do with a stored pick, independent of any live host — the pure
/// half of the resolver, so the decision table is testable on hosts where
/// touching cpal at all is unsafe (a CI Windows session without an audio
/// service AVs inside WASAPI host init).
enum Decision {
    Default,
    ByParsedId(DeviceId),
    Unreadable(String),
}

fn resolve_decision(stored_id: Option<&str>) -> Decision {
    let Some(raw) = stored_id.filter(|id| !id.is_empty()) else {
        return Decision::Default;
    };
    match DeviceId::from_str(raw) {
        Ok(id) => Decision::ByParsedId(id),
        Err(_) => Decision::Unreadable(raw.to_string()),
    }
}

fn default_output(host: &Host) -> Result<Device, String> {
    host.default_output_device()
        .ok_or_else(|| "cpal: no default output device".to_string())
}

fn log_fallback(message: &str) {
    crate::diagnostics_log::write(
        crate::diagnostics_log::LogLevel::Warn,
        crate::diagnostics_log::kinds::VOICE,
        "audio-devices",
        message,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // MOSH-117: a call setting up the iPhone's audio session reroutes a
    // ringtone that is still playing.
    #[test]
    fn an_ios_route_change_is_a_note_and_a_dead_stream_an_error() {
        let route =
            cpal::Error::with_message(cpal::ErrorKind::StreamInvalidated, IOS_ROUTE_CHANGED);
        let reset = cpal::Error::with_message(
            cpal::ErrorKind::StreamInvalidated,
            "Audio media services were reset",
        );
        let switched = cpal::Error::new(cpal::ErrorKind::DeviceChanged);
        assert_eq!(stream_error_level(&route, true), LogLevel::Info);
        assert_eq!(stream_error_level(&route, false), LogLevel::Error);
        assert_eq!(stream_error_level(&reset, true), LogLevel::Error);
        assert_eq!(stream_error_level(&switched, false), LogLevel::Info);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mosh-audio-devices-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    // The decision table is PURE (no host touch): a CI Windows session
    // without an audio service AVs inside WASAPI host init, so the
    // resolver's decision half is tested without opening any host, and
    // the device resolution itself is device-integration-validated.
    //
    // `DeviceId::from_str` only accepts host names compiled into THIS
    // platform (a `coreaudio:` id is unreadable on Windows and vice
    // versa), so the parse-positive case builds its id from the
    // platform's own host name.
    fn this_platform_host_prefix() -> String {
        let host = cpal::platform::available_hosts()
            .first()
            .map(|id| id.name().to_ascii_lowercase())
            .unwrap_or_else(|| "unknown".to_string());
        format!("{host}:test-device")
    }

    #[test]
    fn decision_table_none_and_empty_go_to_default() {
        assert!(matches!(resolve_decision(None), Decision::Default));
        assert!(matches!(resolve_decision(Some("")), Decision::Default));
    }

    #[test]
    fn decision_table_parses_a_wellformed_id() {
        let wellformed = this_platform_host_prefix();
        let Decision::ByParsedId(id) = resolve_decision(Some(&wellformed)) else {
            panic!("a well-formed id ({wellformed}) must parse into the ByParsedId arm");
        };
        assert_eq!(id.to_string(), wellformed);
    }

    #[test]
    fn decision_table_routes_garbage_to_the_unreadable_arm() {
        // Garbage everywhere: a host name no platform carries, and a
        // string without a colon. Both degrade (never error) in the
        // host-touching half.
        for garbage in ["host-that-does-not-exist:device", "no-colon-at-all"] {
            let Decision::Unreadable(raw) = resolve_decision(Some(garbage)) else {
                panic!("garbage input ({garbage}) must land in the Unreadable arm");
            };
            assert_eq!(raw, garbage);
        }
    }

    #[test]
    fn picks_round_trip_and_reset_shrinks_the_file() {
        let dir = scratch("roundtrip");
        assert_eq!(
            load(&dir),
            AudioDevicesSetting::default(),
            "nothing stored yet — system defaults"
        );

        save(
            &dir,
            &AudioDevicesSetting {
                input_device_id: Some("avcapture:Built-in Microphone".to_string()),
                output_device_id: Some("coreaudio:AppleHDAEngineOutput".to_string()),
                ..Default::default()
            },
        )
        .expect("picks should save");
        let stored = load(&dir);
        assert_eq!(
            stored.input_device_id.as_deref(),
            Some("avcapture:Built-in Microphone")
        );
        assert_eq!(
            stored.output_device_id.as_deref(),
            Some("coreaudio:AppleHDAEngineOutput")
        );

        // Reset to default: only the input stays, the output key vanishes.
        save(
            &dir,
            &AudioDevicesSetting {
                input_device_id: Some("avcapture:Built-in Microphone".to_string()),
                output_device_id: None,
                ..Default::default()
            },
        )
        .expect("reset should save");
        let stored = load(&dir);
        assert_eq!(stored.output_device_id, None, "a reset is the default");
        assert!(stored.input_device_id.is_some(), "the other pick survives");
        let raw = fs::read_to_string(setting_path(&dir)).expect("file readable");
        assert!(
            !raw.contains("output_device_id"),
            "a reset pick must not persist as a null key"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn video_is_mirrored_until_turned_off() {
        let dir = scratch("mirror");
        assert!(load(&dir).mirrors_video(), "mirrored before any choice");
        update(&dir, |setting| setting.set_mirror_video(false)).expect("choice should save");
        assert!(!load(&dir).mirrors_video());
        update(&dir, |setting| setting.set_mirror_video(true)).expect("choice should save");
        assert!(load(&dir).mirrors_video());
        let raw = fs::read_to_string(setting_path(&dir)).expect("file readable");
        assert!(
            !raw.contains("mirror_video"),
            "the default does not persist"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_or_missing_file_reads_as_defaults() {
        let dir = scratch("broken");
        fs::create_dir_all(&dir).expect("scratch dir should exist");
        fs::write(setting_path(&dir), b"{not json").expect("broken file should write");
        assert_eq!(
            load(&dir),
            AudioDevicesSetting::default(),
            "a malformed file is the default, not an error"
        );
        assert_eq!(
            load(&dir.join("missing")),
            AudioDevicesSetting::default(),
            "a missing dir is the default"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // A stale pick (device unplugged) is a VALID stored answer; the
    // resolver at use time owns the fallback, so the store must hand it
    // through untouched.
    #[test]
    fn a_stale_pick_is_returned_untouched() {
        let dir = scratch("stale");
        save(
            &dir,
            &AudioDevicesSetting {
                input_device_id: None,
                output_device_id: Some("coreaudio:gone-device".to_string()),
                ..Default::default()
            },
        )
        .expect("stale pick should save");
        assert_eq!(
            load(&dir).output_device_id.as_deref(),
            Some("coreaudio:gone-device"),
            "the store does not validate picks — resolution at use time does"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
