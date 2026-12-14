//! `flutter_rust_bridge` facade over the mosh-core runtimes.
//!
//! This is the *only* Rust surface the Dart bridge sees, per ADR 0010.
//! The surface has two shapes. The kind-specific facades (`private_dm`,
//! `channel`, `private_group`, `org`, ...) keep the commands
//! that are genuinely one kind's: invites, join/create, typed polls and
//! lists, DM offers, the voice-call pipeline. The actions every conversation
//! kind shares — send, retry, attachment send/download/cancel, leave — exist
//! once in `conversation`, kind-tagged and returning a typed error (ADR 0024).
//!
//! The facade stays intentionally thin: it delegates to the existing
//! runtimes (`mosh_runtime`, `private_dm_runtime`, `channel_runtime`,
//! `private_group_runtime`, `org_runtime`, etc.)
//! and does not introduce new domain logic. Argument and return types are
//! kept bridge-friendly so `flutter_rust_bridge` can generate the Dart
//! bindings without manual glue.

pub mod anonymity;
pub mod background;
/// Facade for the contact address and its message requests.
pub mod contact_address;
pub mod device_link;
/// Facade for app-level health: `app_diagnostics` /
/// `native_runtime_status`.
pub mod diagnostics;
pub mod plus;

/// Shared process-global runtime resources (Moss node + attachment store +
/// persistence) + the two mobile-inject knobs (`set_history_dek`,
/// `set_app_data_dir`). Borrowed by every runtime facade.
pub mod shared_runtime;

pub mod native_call;
/// Facade for the `private_dm_*` family of commands.
pub mod private_dm;

/// Facade for the `channel_*` family of commands.
pub mod channel;

/// Facade for the `private_group_*` family of commands.
pub mod private_group;

/// Facade for the Tor bridges the user entered.
pub mod tor_bridges;

/// Facade for waking iPhones, in DMs and groups alike.
pub mod wake;

/// Unified attachment range facade used by the local media HTTP server.
pub mod attachment_stream;

/// Facade for the `org_*` family of commands.
pub mod org;

/// Facade for `list_network_interfaces`.
pub mod network;

/// Facade for the desktop's consent to relay others' onion traffic.
pub mod onion_relay;

/// Facade for the `detect_vpn` / `get_bind_interface` / VPN-bypass-consent
/// commands.
pub mod vpn;

/// Facade for the audio-device picks: `list_output_devices` (cpal
/// enumeration) and the stored input/output device ids
/// (`audio-devices.json` in the data dir). The input id is consumed by
/// Dart (`record`'s `RecordConfig.device`); the output id resolves to a
/// cpal device inside the ringtone start.
pub mod audio_devices;

/// Facade for joining the pieces of a paused and resumed voice recording.
pub mod voice_clip;

/// Facade for the CPAL-backed bundled voice-call ringtone.
pub mod voice_call_ringtone;

/// The one error the bridge speaks for every conversation kind. See ADR 0024:
/// the shared conversation actions return this instead of a flattened string,
/// so Dart can branch on what to do about a failure rather than on its text.
pub mod conversation_bridge;

/// The six shared conversation actions (ADR 0024), kind-tagged by
/// `BridgeConversationRef` and typed-errored by `ConversationBridgeError`.
pub mod conversation;

/// The kind facades' actions proved to answer the typed bridge error, one
/// live test per runtime. Kept out of the facades so they stay under the
/// file budget.
#[cfg(test)]
mod facade_error_tests;

mod runtime_owner;
