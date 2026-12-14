//! Notices a VPN bypass that leads nowhere.
//!
//! A VPN with a kill switch (iOS `includeAllNetworks`, a desktop client's
//! firewall rule) drops everything that leaves outside its tunnel. A bypass
//! binds Moss to the physical interface, so under such a VPN it reaches
//! nobody and looks like an ordinary outage. The OS does not say a kill
//! switch is on; what can be seen is its effect. Moss being bound, the
//! tunnel owning the default route and no peer for a while is only a reason
//! to look: a quiet network shows the same. The verdict comes from
//! [`crate::vpn_probe`], which asks one tracker through both paths.
//! A blocked bypass is reported, never switched around silently: unbinding
//! would be the app overriding an answer the person gave.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Weak;
use std::time::{Duration, Instant};

use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::shared_node::SharedMossNode;
use crate::vpn_probe::{self, Adapter, Probe};

/// How long a bound node may be peerless under a VPN before the path is
/// probed. A node that just started or just moved needs its trackers and a
/// handshake first; half a minute is several times that.
const BLOCKED_AFTER: Duration = Duration::from_secs(30);

/// How long one probe's answer stands while the node stays peerless.
const PROBE_EVERY: Duration = Duration::from_secs(60);

/// How often the three cheap facts are read.
const WATCH_INTERVAL: Duration = Duration::from_secs(3);

static BLOCKED: AtomicBool = AtomicBool::new(false);

/// Whether the bypass is on and the VPN appears to block it, as of the last
/// observation.
pub fn is_blocked() -> bool {
    BLOCKED.load(Ordering::Relaxed)
}

/// One reading of the three facts a blocked bypass shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sample {
    /// Moss is bound to a physical interface.
    pub bound: bool,
    /// A VPN tunnel owns the default route.
    pub vpn_owns_route: bool,
    /// Peers Moss is connected to; `None` when no node is running.
    pub peers: Option<i32>,
    /// When the running node was born. A replaced node starts with no peers
    /// and is owed the grace again.
    pub born_ms: u64,
}

impl Sample {
    fn suspicious(self) -> bool {
        self.bound && self.vpn_owns_route && self.peers == Some(0)
    }

    /// Reads the process and `node`. The inventory is not touched while
    /// nothing is bound, which is every host that never turned a bypass on.
    pub(crate) fn read(node: &SharedMossNode) -> Self {
        let bound = crate::moss_ffi::current_bind_interface().is_some();
        let vpn_owns_route = bound
            && crate::network_inventory::list_interfaces()
                .is_ok_and(|list| list.iter().any(|i| i.is_vpn && i.is_default_route));
        let running = (bound && vpn_owns_route).then(|| node.current()).flatten();
        let born_ms = running.as_ref().map_or(0, |node| node.born_ms());
        let peers = running
            .and_then(|node| node.mesh_info_json())
            .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
            .and_then(|info| info["peer_count"].as_i64())
            .map(|peers| peers as i32);
        Self {
            bound,
            vpn_owns_route,
            peers,
            born_ms,
        }
    }
}

/// Turns a run of samples into the blocked verdict.
#[derive(Default)]
pub(crate) struct BlockedWatch {
    suspicious_since: Option<Instant>,
    born_ms: u64,
    probed_at: Option<Instant>,
    blocked: bool,
}

impl BlockedWatch {
    /// Takes one sample and publishes the verdict. Any sample that is not
    /// suspicious clears it at once: one connected peer proves the path.
    /// `probe` is asked only for a node that stayed suspicious past the
    /// grace, and then no more often than [`PROBE_EVERY`].
    pub(crate) fn observe(
        &mut self,
        sample: Sample,
        now: Instant,
        probe: impl FnOnce() -> Probe,
    ) -> bool {
        let blocked = self.verdict(sample, now, probe);
        BLOCKED.store(blocked, Ordering::Relaxed);
        blocked
    }

    fn verdict(&mut self, sample: Sample, now: Instant, probe: impl FnOnce() -> Probe) -> bool {
        if !sample.suspicious() || sample.born_ms != self.born_ms {
            *self = Self {
                born_ms: sample.born_ms,
                ..Self::default()
            };
        }
        if !sample.suspicious() {
            return false;
        }
        let since = *self.suspicious_since.get_or_insert(now);
        if now.duration_since(since) < BLOCKED_AFTER {
            return false;
        }
        let due = self
            .probed_at
            .is_none_or(|at| now.duration_since(at) >= PROBE_EVERY);
        if due {
            self.probed_at = Some(now);
            self.settle(probe());
        }
        self.blocked
    }

    /// A probe that heard nothing either way leaves the last answer be: a
    /// host that dropped offline has not stopped being blocked, nor started.
    fn settle(&mut self, probe: Probe) {
        let blocked = match probe {
            Probe::Blocked => true,
            Probe::Clear => false,
            Probe::Unknown => return,
        };
        if blocked != self.blocked {
            let state = if blocked {
                "blocks"
            } else {
                "no longer blocks"
            };
            log(&format!("the VPN {state} the bypass path"));
        }
        self.blocked = blocked;
    }
}

/// Watches for a blocked bypass for the life of `node`, on a thread of its
/// own: a probe waits on the network, and the watcher that moves the node
/// between interfaces must not wait with it.
pub(crate) fn watch(node: Weak<SharedMossNode>) {
    let spawned = std::thread::Builder::new()
        .name("vpn-blocked".into())
        .spawn(move || {
            let mut blocked = BlockedWatch::default();
            loop {
                std::thread::sleep(WATCH_INTERVAL);
                let Some(node) = node.upgrade() else {
                    return;
                };
                blocked.observe(Sample::read(&node), Instant::now(), probe_bound);
            }
        });
    if let Err(error) = spawned {
        log(&format!("a blocked VPN bypass is not watched: {error}"));
    }
}

/// Probes the adapter Moss is bound to now. An adapter that left the
/// inventory cannot be asked, and says nothing about the VPN.
fn probe_bound() -> Probe {
    crate::network_inventory::list_interfaces()
        .ok()
        .and_then(|interfaces| Adapter::bound(&interfaces))
        .map_or(Probe::Unknown, |adapter| vpn_probe::probe(&adapter))
}

fn log(message: &str) {
    dlog::write(LogLevel::Warn, kinds::CONNECT, "vpn-bypass", message);
}

#[cfg(test)]
#[path = "vpn_blocked_tests.rs"]
mod tests;
