pub mod account_id;
pub mod account_key;
pub mod attachment_crypto;
pub mod attachment_runtime;
pub mod attachment_store;
pub mod audio_devices;
pub mod channel_runtime;
pub mod chat_names;
pub mod commit_sequencer;
pub mod contact_address;
pub mod conversation;
pub mod crash_reporting;
pub mod device_link;
pub mod diagnostics_log;
pub mod event_capture;
pub mod file_secret_store;
mod frb_generated; /* AUTO INJECTED BY flutter_rust_bridge. This line may not be accurate, and you can change it according to your needs. */
pub mod inbox;
mod json_setting;
pub mod message_id;
pub mod mls_crypto;
pub mod mls_storage;
pub mod moss_ffi;
pub mod moss_runtime;
mod native_call;
pub mod network_inventory;
pub mod node_addresses;
pub mod onion_address;
pub mod onion_relay;
pub mod openmls_crypto;
pub mod org_envelope;
pub mod org_roster;
pub mod org_runtime;
pub mod org_signing;
pub mod outbound_delivery;
pub mod persistence;
pub mod plus;
pub mod private_dm_runtime;
pub mod private_group_runtime;
pub mod read_receipts;
mod room_routes;
mod room_secret;
pub mod secure_storage;
pub mod shared_node;
mod signature_verification;
pub mod stream_transport;
pub mod voice_clip;
mod vpn_blocked;
pub mod vpn_consent;
mod vpn_follow;
mod vpn_probe;

// Flutter-rewrite bridge facade (ADR 0010)
#[cfg(target_os = "android")]
mod android;
pub mod api;
#[cfg(any(test, target_os = "android", target_os = "ios"))]
mod mobile_media;

mod sender_auth;

// Reuse the independent-installation harness for private legacy-format fixtures.
#[cfg(test)]
extern crate self as mosh_core;

pub mod message_deletion;
#[cfg(test)]
#[path = "../tests/support/temp_directory.rs"]
mod test_temp_directory;
