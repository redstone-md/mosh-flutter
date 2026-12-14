//! Shared process-global runtime resources for the `api` facade (ADR 0016).
//
// The four runtimes (`PrivateDmRuntime`, `ChannelRuntime`,
// `PrivateGroupRuntime`, `OrgRuntime`) all share ONE Moss
// node + ONE attachment store + ONE persistence store: a
// single `SharedResources` constructed once
// (via `ensure_shared_resources`) and borrowed by every runtime's
// `construct_runtime`.
//
// The two mobile-inject knobs (`INJECTED_DEK`, `APP_DATA_DIR`) live here
// too -- they affect construction and are read once at construct time, so a
// process-global `OnceLock` matches the "set once, read at construct"
// lifetime. They were previously in `api/private_dm.rs`; moved here so the
// channel/group facades can read them without a private_dm dependency (the
// knobs are platform-channel concerns, not DM-specific).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::account_key::set_account_keystore;
use crate::api::anonymity::Anonymity;
use crate::api::wake::HeldWakes;
use crate::attachment_store::AttachmentStore;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::moss_ffi::MossFfiRuntime;
use crate::persistence::Persistence;
use crate::private_dm_runtime::{MossDmTransport, RoutedDmTransport};
use crate::shared_node::SharedMossNode;
use crate::vpn_follow::BindingPolicy;

/// The at-rest DEK injected by the mobile platform channel (ADR 0011).
static INJECTED_DEK: OnceLock<[u8; 32]> = OnceLock::new();

/// The app-private data directory bridged from the platform channel (ADR
/// 0010, M-5). Read ONCE at construct time, so a process-global `OnceLock`
/// matches the lifetime.
static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The shared Moss node + attachment store + persistence, constructed once
/// per process and borrowed by every runtime facade (DM, channel, group,
/// org). Holds `Arc`s so each runtime can clone the references into its own
/// `from_shared_node` call without re-loading Moss or re-opening the DB.
/// `Err` after a failed first construction (cached so later calls report
/// the original error instead of retrying into the same failure).
static SHARED_RESOURCES: OnceLock<Result<SharedResources, String>> = OnceLock::new();

/// The shared Moss node + the two stores a runtime borrows. Cheap to clone
/// (three `Arc` bumps) so each facade can `ensure_shared_resources().clone()`
/// at construct time.
#[flutter_rust_bridge::frb(opaque)]
#[derive(Clone)]
pub struct SharedResources {
    pub(crate) shared_node: Arc<SharedMossNode>,
    pub(crate) attachment_store: Arc<AttachmentStore>,
    pub(crate) persistence: Option<Arc<Persistence>>,
}

/// Mobile startup may repeat the same DEK after activity recreation.
/// A different DEK would orphan the database and is refused.
pub fn set_history_dek(dek: Vec<u8>) -> Result<(), String> {
    let fixed = dek.try_into().map_err(|dek: Vec<u8>| {
        format!(
            "set_history_dek: DEK must be exactly 32 bytes, got {}",
            dek.len()
        )
    })?;
    inject_once(
        &INJECTED_DEK,
        fixed,
        "set_history_dek: DEK already injected with a different value; re-injection is not allowed",
    )
}

/// Mobile startup may repeat the same path; a different path is refused.
pub fn set_app_data_dir(path: String) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("set_app_data_dir: path must be a non-empty directory".to_string());
    }
    crate::diagnostics_log::install_panic_hook();
    inject_once(
        &APP_DATA_DIR,
        PathBuf::from(path),
        "set_app_data_dir: app_data_dir already set to a different path; re-setting is not allowed",
    )?;
    #[cfg(target_os = "ios")]
    crate::diagnostics_log::capture_crash_output();
    crate::diagnostics_log::layers::release_held();
    crate::conversation::mesh_log::follow();
    Ok(())
}

fn inject_once<T: PartialEq>(cell: &OnceLock<T>, value: T, error: &str) -> Result<(), String> {
    match cell.set(value) {
        Ok(()) => Ok(()),
        Err(value) if cell.get() == Some(&value) => Ok(()),
        Err(_) => Err(error.to_string()),
    }
}

/// Tor and the "always anonymous" switch, made the first time something
/// asks (ADR 0058), without the Moss node.
static ANONYMITY: OnceLock<Anonymity> = OnceLock::new();

/// Whether the app may run Tor, kept apart from the transport so a phone
/// can say so before the data dir is known. Held while the transport is
/// made, so no answer falls between the two.
static TOR_ALLOWED: Mutex<bool> = Mutex::new(true);

/// The one route policy chats, groups and orgs share.
static ROUTES: OnceLock<Arc<RoutedDmTransport>> = OnceLock::new();

/// Anonymous wakes waiting for Tor; they outlive any one runtime.
static HELD_WAKES: Mutex<HeldWakes> = Mutex::new(HeldWakes::new());

pub(crate) fn anonymity() -> &'static Anonymity {
    if let Some(anonymity) = ANONYMITY.get() {
        return anonymity;
    }
    let allowed = TOR_ALLOWED
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    ANONYMITY.get_or_init(|| Anonymity::open(&resolved_data_dir(), *allowed))
}

/// The anonymous wakes waiting for Tor, for `api::wake` alone.
pub(crate) fn held_wakes() -> std::sync::MutexGuard<'static, HeldWakes> {
    HELD_WAKES.lock().unwrap_or_else(|error| error.into_inner())
}

/// Whether the app may run Tor now, for the transport made later too.
pub(crate) fn allow_tor(allowed: bool) {
    let mut current = TOR_ALLOWED
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    *current = allowed;
    if let Some(anonymity) = ANONYMITY.get() {
        anonymity.tor.set_allowed(allowed);
    }
}

/// Whether some room needs Tor now, as the route policy says: one reached
/// over Tor, or a trusted one whose counterpart was not heard on Moss and
/// may reach us only at our onion. A hosted contact address alone does not.
pub(crate) fn rooms_need_tor() -> bool {
    ROUTES.get().is_some_and(|routes| routes.any_needs_tor())
}

/// Whether Android waits in the background for a room that needs Tor: Tor
/// then stays up off screen too. An installation whose contacts are all
/// trusted and heard still stops it on leaving.
pub(crate) fn keep_tor_waiting(waiting: bool) {
    if let Some(anonymity) = ANONYMITY.get() {
        anonymity.tor.set_waiting(waiting);
    }
}

/// The route policy over `shared_node` and Tor: a group is judged by the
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

/// Lazily construct the shared resources once, then return a clone. Each
/// runtime facade calls this at construct time and hands the clones to its
/// `from_shared_node(shared_node, attachment_store, persistence)` ctor.
pub fn ensure_shared_resources() -> Result<SharedResources, String> {
    SHARED_RESOURCES
        .get_or_init(|| {
            construct_resources().inspect_err(|error| {
                dlog::report_failure(
                    kinds::STARTUP,
                    "shared",
                    &format!("shared resources: {error}"),
                )
            })
        })
        .clone()
}

/// The shared node when the resources are already built. Never builds them,
/// so a settings change does not start the network.
pub(crate) fn built_shared_node() -> Option<Arc<SharedMossNode>> {
    let resources = SHARED_RESOURCES.get()?.as_ref().ok()?;
    Some(Arc::clone(&resources.shared_node))
}

/// Whether the shared resources were built and failed. A runtime that
/// fails after them names the same cause, which was already reported.
pub(crate) fn shared_resources_failed() -> bool {
    matches!(SHARED_RESOURCES.get(), Some(Err(_)))
}

/// Resolve the data dir: `<app_data_dir>/mosh` when injected, else the
/// temp-dir `mosh` dir.
/// The at-rest history database. Single definition so the diagnostics facade
/// reports the same path `construct_resources` opens.
pub(crate) fn database_path() -> PathBuf {
    resolve_data_dir(APP_DATA_DIR.get().map(PathBuf::as_path)).join("history.redb")
}

pub(crate) fn resolve_data_dir(app_data_dir: Option<&std::path::Path>) -> PathBuf {
    match app_data_dir {
        Some(dir) => dir.join("mosh"),
        None => std::env::temp_dir().join("mosh"),
    }
}

/// The resolved data dir with the injected `APP_DATA_DIR` applied. Use
/// for non-runtime state that lives next to the encrypted history store
/// (e.g. VPN-bypass consent). When no platform channel injected a dir,
/// the temp `mosh` dir is used (tests, hosts without path_provider).
pub(crate) fn resolved_data_dir() -> PathBuf {
    resolve_data_dir(APP_DATA_DIR.get().map(PathBuf::as_path))
}

/// Whether the app named its data dir; before that, [`resolved_data_dir`]
/// answers the temp dir.
pub(crate) fn data_dir_injected() -> bool {
    APP_DATA_DIR.get().is_some()
}

/// Build the shared resources once. Loads Moss, opens the encrypted
/// at-rest store under the resolved data dir, wires the keystore, and
/// builds the attachment store + shared node. Returns `Err` on any failure
/// (cached by the `OnceLock` so later calls report the same cause).
fn construct_resources() -> Result<SharedResources, String> {
    let moss = MossFfiRuntime::load_default().map_err(|error| error.to_string())?;
    let data_dir = resolve_data_dir(APP_DATA_DIR.get().map(PathBuf::as_path));
    std::fs::create_dir_all(&data_dir).map_err(|error| format!("mkdir data dir: {error}"))?;
    let db_path = database_path();
    let persistence = match INJECTED_DEK.get() {
        Some(dek) => Persistence::open_with_dek(&db_path, *dek),
        None => Persistence::open(&db_path),
    }
    .map_err(|error| error.to_string())?;
    let persistence = Arc::new(persistence);
    set_account_keystore(persistence.clone());
    restore_vpn_bypass(&data_dir);
    let shared_node = SharedMossNode::new(Arc::new(moss));
    crate::vpn_follow::watch(
        data_dir.clone(),
        Arc::downgrade(&shared_node),
        crate::api::anonymity::move_started_node,
    );
    crate::vpn_blocked::watch(Arc::downgrade(&shared_node));
    let relay = crate::onion_relay::load(&data_dir, crate::onion_relay::ON_PHONE);
    shared_node
        .set_onion_relay(relay)
        .map_err(|error| error.to_string())?;
    let attachment_store =
        Arc::new(AttachmentStore::new(data_dir).map_err(|error| error.to_string())?);
    Ok(SharedResources {
        shared_node,
        attachment_store,
        persistence: Some(persistence),
    })
}

/// Restore the saved adapter once, before the shared node can start. A stale
/// choice must not block startup, and explicit process overrides take priority.
/// A host that follows the network binds the adapter that is up right now.
fn restore_vpn_bypass(data_dir: &Path) {
    if crate::moss_ffi::current_bind_interface().is_some() {
        return;
    }
    let Some(consent) = crate::vpn_consent::load(data_dir) else {
        return;
    };
    let binding = crate::network_inventory::list_interfaces().and_then(|interfaces| {
        crate::vpn_follow::binding(&consent, &interfaces, BindingPolicy::host())
            .ok_or_else(|| "saved VPN adapter unavailable".to_string())
    });
    match binding {
        Ok(name) => crate::moss_ffi::set_bind_interface(Some(name)),
        Err(error) => dlog::write(
            LogLevel::Warn,
            kinds::CONNECT,
            "vpn-bypass",
            &format!("VPN bypass unavailable; using default routing: {error}"),
        ),
    }
}
