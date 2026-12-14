//! Keeps a consented VPN bypass on the interface that is actually up.
//!
//! A desktop adapter is a deliberate pick that stays put: the saved name is
//! bound at launch and a change waits for a restart. A phone has no such
//! adapter. It moves between Wi-Fi and cellular all day and cannot relaunch
//! itself, so a binding fixed at launch strands Moss on a radio that is no
//! longer connected. There the consent means "go around the tunnel", and
//! this module keeps choosing the physical interface that can do it.

use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;

use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::network_inventory::NetworkInterfaceInfo;
use crate::shared_node::SharedMossNode;
use crate::vpn_consent::{self, VpnBypassConsent};

/// How often the interface list is compared with the binding. Reading it is
/// one `getifaddrs` call; a few seconds is how long a call would stall on a
/// network change anyway.
const WATCH_INTERVAL: Duration = Duration::from_secs(3);

/// How a saved consent maps onto an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingPolicy {
    /// The adapter the user picked, and nothing else.
    Pinned,
    /// Whichever physical interface carries traffic now.
    Follow,
}

impl BindingPolicy {
    pub fn host() -> Self {
        if cfg!(target_os = "ios") {
            Self::Follow
        } else {
            Self::Pinned
        }
    }
}

/// The interface a saved consent binds right now, if any can carry it.
pub fn binding(
    consent: &VpnBypassConsent,
    interfaces: &[NetworkInterfaceInfo],
    policy: BindingPolicy,
) -> Option<String> {
    match policy {
        BindingPolicy::Pinned => vpn_consent::resolve(consent, interfaces),
        BindingPolicy::Follow => follow(interfaces),
    }
    .map(|iface| iface.name.clone())
}

/// The physical interface to leave the tunnel through.
///
/// With no VPN up the OS has already chosen, and its default route wins.
/// Under a VPN the default route is the tunnel, so the order is the one
/// the OS itself uses: Wi-Fi and wired (`en`) before cellular (`pdp_ip`).
pub fn follow(interfaces: &[NetworkInterfaceInfo]) -> Option<&NetworkInterfaceInfo> {
    interfaces
        .iter()
        .filter(|iface| can_carry(iface))
        .min_by_key(|iface| {
            (
                !iface.is_default_route,
                radio_rank(&iface.name),
                &iface.name,
            )
        })
}

fn can_carry(iface: &NetworkInterfaceInfo) -> bool {
    let routable = iface
        .ipv4
        .as_deref()
        .is_some_and(|ip| !ip.is_empty() && !ip.starts_with("169.254."));
    iface.is_up && !iface.is_loopback && !iface.is_virtual && routable
}

fn radio_rank(name: &str) -> u8 {
    match name.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "en" => 0,
        "pdp_ip" => 2,
        _ => 1,
    }
}

/// The binding to move to, or `None` to stay. Withdrawn consent unbinds.
/// With consent and no usable interface the host is offline: nothing would
/// work bound or unbound, so the binding is left for the radio's return.
pub fn next_binding(
    consent: Option<&VpnBypassConsent>,
    interfaces: &[NetworkInterfaceInfo],
    current: Option<&str>,
) -> Option<Option<String>> {
    let wanted = match consent {
        None => None,
        Some(_) => Some(follow(interfaces)?.name.clone()),
    };
    (wanted.as_deref() != current).then_some(wanted)
}

/// Starts following network changes for the life of `node`, on hosts whose
/// policy is to follow. Elsewhere it does nothing.
pub(crate) fn watch(data_dir: PathBuf, node: Weak<SharedMossNode>) {
    if BindingPolicy::host() != BindingPolicy::Follow {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("vpn-follow".into())
        .spawn(move || {
            while let Some(node) = node.upgrade() {
                check(&data_dir, &node);
                drop(node);
                std::thread::sleep(WATCH_INTERVAL);
            }
        });
    if let Err(error) = spawned {
        log(&format!("network changes are not followed: {error}"));
    }
}

/// One comparison of the saved consent and live interfaces with the binding.
pub(crate) fn check(data_dir: &Path, node: &SharedMossNode) {
    let Ok(interfaces) = crate::network_inventory::list_interfaces() else {
        return;
    };
    let consent = vpn_consent::load(data_dir);
    let current = crate::moss_ffi::current_bind_interface();
    let Some(next) = next_binding(consent.as_ref(), &interfaces, current.as_deref()) else {
        return;
    };
    let target = next.clone().unwrap_or_else(|| "default routing".into());
    match node.rebind(next) {
        Ok(()) => log(&format!("VPN bypass moved to {target}")),
        Err(error) => log(&format!("VPN bypass could not move to {target}: {error}")),
    }
}

fn log(message: &str) {
    dlog::write(LogLevel::Warn, kinds::CONNECT, "vpn-bypass", message);
}

#[cfg(test)]
#[path = "vpn_follow_tests.rs"]
mod tests;
