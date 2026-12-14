//! Notices a VPN bypass that leads nowhere.
//!
//! A VPN with a kill switch (iOS `includeAllNetworks`, a desktop client's
//! firewall rule) drops everything that leaves outside its tunnel. A bypass
//! binds Moss to the physical interface, so under such a VPN it reaches
//! nobody and looks like an ordinary outage. The OS does not say a kill
//! switch is on; what can be seen is its effect: Moss is bound, the tunnel
//! owns the default route, and no peer has been connected for a while.
//! That is reported as a likely cause, never switched around silently:
//! unbinding would be the app overriding an answer the person gave.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::shared_node::SharedMossNode;

/// How long a bound node may be peerless under a VPN before it is called
/// blocked. A node that just started or just moved needs its trackers and a
/// handshake first; half a minute is several times that.
const BLOCKED_AFTER: Duration = Duration::from_secs(30);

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
}

impl BlockedWatch {
    /// Takes one sample and publishes the verdict. Any sample that is not
    /// suspicious clears it at once: one connected peer proves the path.
    pub(crate) fn observe(&mut self, sample: Sample, now: Instant) -> bool {
        let blocked = self.verdict(sample, now);
        BLOCKED.store(blocked, Ordering::Relaxed);
        blocked
    }

    fn verdict(&mut self, sample: Sample, now: Instant) -> bool {
        if !sample.suspicious() || sample.born_ms != self.born_ms {
            self.born_ms = sample.born_ms;
            self.suspicious_since = None;
        }
        if !sample.suspicious() {
            return false;
        }
        let since = *self.suspicious_since.get_or_insert(now);
        now.duration_since(since) >= BLOCKED_AFTER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCKED_SAMPLE: Sample = Sample {
        bound: true,
        vpn_owns_route: true,
        peers: Some(0),
        born_ms: 0,
    };

    #[test]
    fn a_bound_peerless_node_under_a_vpn_is_blocked_only_after_the_grace() {
        let mut watch = BlockedWatch::default();
        let start = Instant::now();
        assert!(!watch.verdict(BLOCKED_SAMPLE, start));
        assert!(!watch.verdict(BLOCKED_SAMPLE, start + BLOCKED_AFTER / 2));
        assert!(watch.verdict(BLOCKED_SAMPLE, start + BLOCKED_AFTER));
    }

    #[test]
    fn one_connected_peer_clears_the_verdict_and_restarts_the_grace() {
        let mut watch = BlockedWatch::default();
        let start = Instant::now();
        watch.verdict(BLOCKED_SAMPLE, start);
        assert!(watch.verdict(BLOCKED_SAMPLE, start + BLOCKED_AFTER));
        let connected = Sample {
            peers: Some(1),
            ..BLOCKED_SAMPLE
        };
        assert!(!watch.verdict(connected, start + BLOCKED_AFTER));
        assert!(!watch.verdict(BLOCKED_SAMPLE, start + BLOCKED_AFTER * 3 / 2));
        assert!(watch.verdict(BLOCKED_SAMPLE, start + BLOCKED_AFTER * 5 / 2));
    }

    /// The watcher itself replaces the node when the network changes, and a
    /// new node has no peers yet: that silence is not the VPN's doing.
    #[test]
    fn a_replaced_node_gets_the_grace_again() {
        let mut watch = BlockedWatch::default();
        let start = Instant::now();
        watch.verdict(BLOCKED_SAMPLE, start);
        let replaced = Sample {
            born_ms: 7,
            ..BLOCKED_SAMPLE
        };
        assert!(!watch.verdict(replaced, start + BLOCKED_AFTER));
        assert!(watch.verdict(replaced, start + BLOCKED_AFTER * 2));
    }

    /// Each fact alone is ordinary: an outage without a bypass, a bypass
    /// with no VPN, and a node that is not running say nothing of a VPN.
    #[test]
    fn an_outage_that_is_not_the_bypass_is_never_blamed_on_the_vpn() {
        let later = Instant::now() + BLOCKED_AFTER * 4;
        for sample in [
            Sample {
                bound: false,
                ..BLOCKED_SAMPLE
            },
            Sample {
                vpn_owns_route: false,
                ..BLOCKED_SAMPLE
            },
            Sample {
                peers: None,
                ..BLOCKED_SAMPLE
            },
        ] {
            let mut watch = BlockedWatch::default();
            assert!(!watch.verdict(sample, Instant::now()));
            assert!(!watch.verdict(sample, later), "{sample:?}");
        }
    }

    #[test]
    fn the_published_verdict_follows_the_observation() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut watch = BlockedWatch::default();
        let start = Instant::now();
        watch.observe(BLOCKED_SAMPLE, start);
        assert!(!is_blocked());
        assert!(watch.observe(BLOCKED_SAMPLE, start + BLOCKED_AFTER));
        assert!(is_blocked());
        let unbound = Sample {
            bound: false,
            ..BLOCKED_SAMPLE
        };
        assert!(!watch.observe(unbound, start + BLOCKED_AFTER));
        assert!(!is_blocked());
    }

    /// A process with no bypass reads as unbound without touching a node.
    #[test]
    fn a_process_without_a_bypass_samples_as_unbound() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = crate::moss_ffi::current_bind_interface();
        crate::moss_ffi::set_bind_interface(None);
        let moss = crate::moss_ffi::MossFfiRuntime::load_default().expect("Moss runtime");
        let node = SharedMossNode::new(std::sync::Arc::new(moss));
        let sample = Sample::read(&node);
        crate::moss_ffi::set_bind_interface(before);
        assert_eq!(
            sample,
            Sample {
                bound: false,
                vpn_owns_route: false,
                peers: None,
                born_ms: 0,
            }
        );
    }
}
