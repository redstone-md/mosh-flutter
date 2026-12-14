//! Anonymity in DMs (MOSH-175): whether Tor works, which contacts are
//! trusted with the direct path, and the "always anonymous" switch.
//!
//! Tor starts the first time something needs it (MOSH-177): an anonymous
//! chat, a contact address or request, or the switch; a wake tunnel holds
//! it only while its connection lasts. A phone runs it only
//! while Mosh is on screen or handles a push, and Android while it waits
//! in the background with a room that only Tor reaches. Its state and the onion
//! service keys stay in the app's data dir, so the installation keeps its
//! .onion across launches.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::api::conversation_bridge::ConversationBridgeError;
use crate::api::shared_runtime::{allow_tor, anonymity};
use crate::json_setting;
use crate::private_dm_runtime::{
    AnonymitySettings, DmTransport, SessionSnapshot, TorDirs, TorDmTransport, TorStatus,
};

#[flutter_rust_bridge::frb(ignore)]
pub(crate) struct Anonymity {
    pub tor: Arc<TorDmTransport>,
    pub settings: Arc<AnonymitySettings>,
}

impl Anonymity {
    /// The Tor transport and the switch as the user last left them in
    /// `data_dir`. A switch that is on needs Tor at once.
    pub(crate) fn open(data_dir: &Path, tor_allowed: bool) -> Self {
        let stored = load(data_dir);
        let tor = TorDmTransport::new(TorDirs::under(data_dir));
        tor.set_allowed(tor_allowed);
        if stored.enabled {
            tor.demand();
        }
        let settings = AnonymitySettings::new(stored.enabled);
        settings.set_max_calls(stored.max_calls);
        Self { tor, settings }
    }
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
    allow_tor(allowed);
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
    update(&crate::api::shared_runtime::resolved_data_dir(), change)
}

/// Changes the settings stored in `data_dir` and writes them back, one
/// change at a time: two read at once would each write over the other.
fn update(data_dir: &Path, change: impl FnOnce(&mut AlwaysAnonymous)) -> Result<(), String> {
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writing = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut stored = load(data_dir);
    change(&mut stored);
    save(data_dir, &stored).map_err(|error| error.to_string())
}

/// Moves the node once every chat left the direct path. Without a chat
/// runtime there is no chat to leave, so the node, if any, moves at once.
fn move_node() {
    match crate::api::private_dm::ensure_runtime() {
        Ok(runtime) => runtime.move_node(),
        Err(_) => move_bare_node(),
    }
}

/// Moves the node for a caller that must not start anything: the bypass
/// watcher runs from launch, before the person has unlocked or opened a
/// chat, and building the chat runtime is not its decision to make.
pub(crate) fn move_started_node() {
    let moved = crate::api::private_dm::with_started(|runtime| runtime.move_node());
    if moved.is_none() {
        move_bare_node();
    }
}

fn move_bare_node() {
    if let Some(node) = crate::api::shared_runtime::ensure_shared_resources()
        .ok()
        .and_then(|resources| resources.shared_node.current())
    {
        node.rotate_network_id();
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

const FILE_NAME: &str = "always-anonymous.json";

/// Off until the user turned it on. A file that is there but cannot be read
/// reads as on, with the maximum call mode: a damaged switch must not show
/// the node to anyone.
fn load(data_dir: &Path) -> AlwaysAnonymous {
    json_setting::read(data_dir, FILE_NAME)
        .unwrap_or_else(|error| {
            crate::diagnostics_log::write(
                crate::diagnostics_log::LogLevel::Warn,
                crate::diagnostics_log::kinds::ROOM,
                "always anonymous",
                &format!("the setting could not be read, so it stays on: {error}"),
            );
            Some(AlwaysAnonymous {
                enabled: true,
                max_calls: true,
            })
        })
        .unwrap_or_default()
}

fn save(data_dir: &Path, stored: &AlwaysAnonymous) -> std::io::Result<()> {
    json_setting::save(data_dir, FILE_NAME, stored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_temp_directory::TempDirectory;

    // A switch the user may have turned on must not read as off because its
    // file was damaged; only a fresh install, with no file, is off.
    #[test]
    fn a_damaged_switch_reads_as_on_and_a_missing_one_as_off() {
        let directory = TempDirectory::new("always-anonymous-damaged");
        assert!(!load(directory.path()).enabled);

        std::fs::write(directory.path().join(FILE_NAME), b"{\"enabled\": tr").unwrap();
        let damaged = load(directory.path());
        assert!(damaged.enabled && damaged.max_calls);

        save(directory.path(), &AlwaysAnonymous::default()).unwrap();
        assert!(!load(directory.path()).enabled);
    }

    // The switch and the call mode change at once, as the settings screen
    // and a linked device may: neither change writes over the other.
    #[test]
    fn two_settings_changed_at_once_both_stay() {
        let directory = TempDirectory::new("always-anonymous-at-once");
        let (go, told) = std::sync::mpsc::channel();
        let (done, finished) = std::sync::mpsc::channel();
        let dir = directory.path().to_path_buf();
        let other = std::thread::spawn(move || {
            told.recv().unwrap();
            update(&dir, |stored| stored.max_calls = true).unwrap();
            let _ = done.send(());
        });

        update(directory.path(), |stored| {
            go.send(()).unwrap();
            // A change that waits for this one never says it is done, so
            // the wait is bounded instead.
            let _ = finished.recv_timeout(std::time::Duration::from_millis(500));
            stored.enabled = true;
        })
        .unwrap();
        other.join().unwrap();

        let stored = load(directory.path());
        assert!(stored.enabled && stored.max_calls);
    }
}
