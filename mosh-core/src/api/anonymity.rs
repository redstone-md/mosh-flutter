//! Anonymity in DMs (MOSH-175): whether Tor works, which contacts are
//! trusted with the direct path, and the "always anonymous" switch.
//!
//! Tor starts with the DM runtime and lives as long as the process. Its
//! state and the onion service key stay in the app's data dir, so the
//! installation keeps its .onion across launches.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::api::conversation_bridge::ConversationBridgeError;
use crate::private_dm_runtime::{
    AnonymitySettings, SessionSnapshot, TorDirs, TorDmTransport, TorStatus,
};

#[flutter_rust_bridge::frb(ignore)]
pub(crate) struct Anonymity {
    pub tor: Arc<TorDmTransport>,
    pub settings: Arc<AnonymitySettings>,
}

/// Starts Tor on first use, with the switch as the user last left it.
pub(crate) fn anonymity() -> &'static Anonymity {
    static ANONYMITY: OnceLock<Anonymity> = OnceLock::new();
    ANONYMITY.get_or_init(|| {
        let data_dir = crate::api::shared_runtime::resolved_data_dir();
        Anonymity {
            tor: TorDmTransport::start(TorDirs::under(&data_dir)),
            settings: AnonymitySettings::new(load(&data_dir)),
        }
    })
}

/// Whether Tor is starting, running, or failed to start.
pub fn tor_status() -> TorStatus {
    anonymity().tor.status()
}

/// Whether every contact, trusted or not, is reached only through Tor.
/// A file read: the settings screen may ask before any chat exists.
pub fn always_anonymous() -> bool {
    load(&crate::api::shared_runtime::resolved_data_dir())
}

/// Turns "always anonymous" on or off. Each chat follows on its next frame.
/// Turning it on also moves the node, so no trusted contact still knows
/// where it runs (ADR 0059).
pub fn set_always_anonymous(enabled: bool) -> Result<(), String> {
    save(&crate::api::shared_runtime::resolved_data_dir(), enabled)
        .map_err(|error| error.to_string())?;
    let was = anonymity().settings.always_anonymous();
    anonymity().settings.set_always_anonymous(enabled);
    if enabled && !was {
        if let Some(node) = crate::api::shared_runtime::ensure_shared_resources()
            .ok()
            .and_then(|resources| resources.shared_node.current())
        {
            let _ = node.rotate_network_id();
        }
    }
    Ok(())
}

/// Trusts a contact with the direct path, or takes that back.
pub fn set_contact_trusted(
    session_id: String,
    trusted: bool,
) -> Result<SessionSnapshot, ConversationBridgeError> {
    crate::api::private_dm::ensure_runtime()?
        .set_contact_trusted(&session_id, trusted)
        .map_err(ConversationBridgeError::from)
}

/// Stored as a plain JSON file like the read-receipts answer: it is not a
/// secret, and it must be readable before the encrypted store opens.
#[derive(Serialize, Deserialize)]
struct AlwaysAnonymous {
    enabled: bool,
}

fn setting_path(data_dir: &Path) -> PathBuf {
    data_dir.join("always-anonymous.json")
}

/// Off unless the user turned it on; an unreadable file reads as off.
fn load(data_dir: &Path) -> bool {
    std::fs::read(setting_path(data_dir))
        .ok()
        .and_then(|raw| serde_json::from_slice::<AlwaysAnonymous>(&raw).ok())
        .is_some_and(|setting| setting.enabled)
}

fn save(data_dir: &Path, enabled: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let body = serde_json::to_vec(&AlwaysAnonymous { enabled })
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    std::fs::write(setting_path(data_dir), body)
}
