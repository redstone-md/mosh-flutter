//! Anonymity in DMs (MOSH-175): whether Tor works, which contacts are
//! trusted with the direct path, and the "always anonymous" switch.
//!
//! Tor starts the first time something needs it (MOSH-177): an anonymous
//! chat, a contact address or request, or the switch. A phone runs it only
//! while Mosh is on screen or handling a push. Its state and the onion
//! service keys stay in the app's data dir, so the installation keeps its
//! .onion across launches.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::api::conversation_bridge::ConversationBridgeError;
use crate::private_dm_runtime::{
    AnonymitySettings, DmTransport, MossDmTransport, RoutedDmTransport, SessionSnapshot, TorDirs,
    TorDmTransport, TorStatus,
};
use crate::shared_node::SharedMossNode;

#[flutter_rust_bridge::frb(ignore)]
pub(crate) struct Anonymity {
    pub tor: Arc<TorDmTransport>,
    pub settings: Arc<AnonymitySettings>,
}

static ANONYMITY: OnceLock<Anonymity> = OnceLock::new();
/// Whether the app may run Tor, kept apart from the transport so a phone
/// can say so before the data dir is known. Held while the transport is
/// made, so no answer falls between the two.
static TOR_ALLOWED: Mutex<bool> = Mutex::new(true);

/// The Tor transport and the switch as the user last left it. A switch
/// that is on needs Tor at once.
pub(crate) fn anonymity() -> &'static Anonymity {
    if let Some(anonymity) = ANONYMITY.get() {
        return anonymity;
    }
    let allowed = TOR_ALLOWED
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    ANONYMITY.get_or_init(|| {
        let data_dir = crate::api::shared_runtime::resolved_data_dir();
        let stored = load(&data_dir);
        let tor = TorDmTransport::new(TorDirs::under(&data_dir));
        tor.set_allowed(*allowed);
        if stored.enabled {
            tor.demand();
        }
        let settings = AnonymitySettings::new(stored.enabled);
        settings.set_max_calls(stored.max_calls);
        Anonymity { tor, settings }
    })
}

static ROUTES: OnceLock<Arc<RoutedDmTransport>> = OnceLock::new();

/// The one route policy chats and groups share: a group is judged by the
/// trust its members' chats carry, and moving the node leaves every room
/// the route no longer allows on Moss first (ADR 0059).
pub(crate) fn routes(shared_node: &Arc<SharedMossNode>) -> Arc<RoutedDmTransport> {
    Arc::clone(ROUTES.get_or_init(|| {
        let anonymity = anonymity();
        RoutedDmTransport::new(
            MossDmTransport::new(Arc::clone(shared_node)),
            anonymity.tor.clone(),
            anonymity.settings.clone(),
        )
    }))
}

/// Whether Tor is idle, starting, running, or failed to start. Asking
/// never starts it.
pub fn tor_status() -> TorStatus {
    anonymity().tor.status()
}

/// Whether the app may run Tor now: a phone says so as Mosh comes on
/// screen or takes a push, and takes it back in the background. Desktops
/// never call it, so they always may.
pub fn set_tor_allowed(allowed: bool) {
    let mut current = TOR_ALLOWED
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    *current = allowed;
    if let Some(anonymity) = ANONYMITY.get() {
        anonymity.tor.set_allowed(allowed);
    }
}

/// Whether every contact, trusted or not, is reached only through Tor.
/// A file read: the settings screen may ask before any chat exists.
pub fn always_anonymous() -> bool {
    load(&crate::api::shared_runtime::resolved_data_dir()).enabled
}

/// Turns "always anonymous" on or off on every linked device (MOSH-178).
pub fn set_always_anonymous(enabled: bool) -> Result<(), String> {
    follow(enabled)?;
    let shared = account_book().and_then(|book| {
        crate::contact_address::lock(&book)
            .choices
            .choose_always_anonymous(enabled, crate::conversation::now_ms())
            .map_err(|error| error.to_string())
    });
    if let Err(error) = shared {
        crate::diagnostics_log::write(
            crate::diagnostics_log::LogLevel::Warn,
            crate::diagnostics_log::kinds::ROOM,
            "always anonymous",
            &format!("linked devices miss the choice: {error}"),
        );
    }
    Ok(())
}

/// Takes the "always anonymous" a linked device chose. The device-link
/// service loop asks after each step, outside its lock.
pub(crate) fn follow_linked_devices() {
    let Ok(book) = account_book() else {
        return;
    };
    let chosen = crate::contact_address::lock(&book)
        .choices
        .always_anonymous();
    if let Some(enabled) = chosen.filter(|enabled| *enabled != always_anonymous()) {
        let _ = follow(enabled);
    }
}

/// The account's address table, where the choices linked devices share
/// are kept.
fn account_book() -> Result<crate::contact_address::SharedBook, String> {
    let store = crate::api::shared_runtime::ensure_shared_resources()?
        .persistence
        .ok_or("no store")?;
    crate::contact_address::shared_book(&store).map_err(|error| error.to_string())
}

/// Turns "always anonymous" on or off here. Each chat follows on its next
/// frame. Turning it on also moves the node, so no trusted contact still
/// knows where it runs (ADR 0059).
fn follow(enabled: bool) -> Result<(), String> {
    store(|stored| stored.enabled = enabled)?;
    let anonymity = anonymity();
    let was = anonymity.settings.always_anonymous();
    anonymity.settings.set_always_anonymous(enabled);
    if enabled {
        anonymity.tor.demand();
    }
    // Channels have no Tor path: their rooms leave Moss before the node
    // moves, and come back when the setting goes off. Groups and orgs
    // follow the route policy, which leaves their rooms as the node moves.
    crate::api::channel::with_started(|runtime| runtime.follow_anonymity(enabled));
    if enabled && !was {
        move_node();
    }
    Ok(())
}

/// Whether anonymous calls run over three relays of distinct operators
/// instead of two. A file read like [`always_anonymous`].
pub fn max_anonymous_calls() -> bool {
    load(&crate::api::shared_runtime::resolved_data_dir()).max_calls
}

/// Turns the maximum mode for anonymous calls on or off, from the next call.
pub fn set_max_anonymous_calls(enabled: bool) -> Result<(), String> {
    store(|stored| stored.max_calls = enabled)?;
    anonymity().settings.set_max_calls(enabled);
    Ok(())
}

/// Changes the stored settings and writes them back.
fn store(change: impl FnOnce(&mut AlwaysAnonymous)) -> Result<(), String> {
    let data_dir = crate::api::shared_runtime::resolved_data_dir();
    let mut stored = load(&data_dir);
    change(&mut stored);
    save(&data_dir, &stored).map_err(|error| error.to_string())
}

/// Moves the node once every chat left the direct path. Without a chat
/// runtime there is no chat to leave, so the node, if any, moves at once.
fn move_node() {
    match crate::api::private_dm::ensure_runtime() {
        Ok(runtime) => runtime.move_node(),
        Err(_) => {
            if let Some(node) = crate::api::shared_runtime::ensure_shared_resources()
                .ok()
                .and_then(|resources| resources.shared_node.current())
            {
                node.rotate_network_id();
            }
        }
    }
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
#[flutter_rust_bridge::frb(ignore)]
#[derive(Default, Serialize, Deserialize)]
struct AlwaysAnonymous {
    enabled: bool,
    /// The maximum mode for anonymous calls (MOSH-179).
    #[serde(default)]
    max_calls: bool,
}

fn setting_path(data_dir: &Path) -> PathBuf {
    data_dir.join("always-anonymous.json")
}

/// Off unless the user turned it on; an unreadable file reads as off.
fn load(data_dir: &Path) -> AlwaysAnonymous {
    std::fs::read(setting_path(data_dir))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

fn save(data_dir: &Path, stored: &AlwaysAnonymous) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let body = serde_json::to_vec(stored)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    std::fs::write(setting_path(data_dir), body)
}
