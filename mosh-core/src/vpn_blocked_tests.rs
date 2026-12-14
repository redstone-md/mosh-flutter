use super::*;
use std::cell::Cell;

const SUSPICIOUS: Sample = Sample {
    bound: true,
    vpn_owns_route: true,
    peers: Some(0),
    born_ms: 0,
};

/// A watch with a scripted probe that counts how often it is asked.
struct Watched {
    watch: BlockedWatch,
    start: Instant,
    asked: Cell<u32>,
}

impl Watched {
    fn new() -> Self {
        Self {
            watch: BlockedWatch::default(),
            start: Instant::now(),
            asked: Cell::new(0),
        }
    }

    fn at(&mut self, after: Duration, sample: Sample, probe: Probe) -> bool {
        let asked = &self.asked;
        self.watch.verdict(sample, self.start + after, || {
            asked.set(asked.get() + 1);
            probe
        })
    }
}

#[test]
fn the_path_is_probed_only_after_the_grace_and_a_blocked_probe_is_the_verdict() {
    let mut watched = Watched::new();
    assert!(!watched.at(Duration::ZERO, SUSPICIOUS, Probe::Blocked));
    assert!(!watched.at(BLOCKED_AFTER / 2, SUSPICIOUS, Probe::Blocked));
    assert_eq!(watched.asked.get(), 0, "a young node is not probed");
    assert!(watched.at(BLOCKED_AFTER, SUSPICIOUS, Probe::Blocked));
    assert_eq!(watched.asked.get(), 1);
}

/// The reason the probe exists: nobody online looks the same from inside
/// as a kill switch, and must not be blamed on the VPN.
#[test]
fn a_peerless_node_whose_adapter_answers_is_not_blocked() {
    let mut watched = Watched::new();
    watched.at(Duration::ZERO, SUSPICIOUS, Probe::Clear);
    assert!(!watched.at(BLOCKED_AFTER, SUSPICIOUS, Probe::Clear));
    assert!(!watched.at(BLOCKED_AFTER * 10, SUSPICIOUS, Probe::Clear));
}

#[test]
fn one_answer_stands_until_the_next_probe_is_due() {
    let mut watched = Watched::new();
    watched.at(Duration::ZERO, SUSPICIOUS, Probe::Blocked);
    assert!(watched.at(BLOCKED_AFTER, SUSPICIOUS, Probe::Blocked));
    let before_due = BLOCKED_AFTER + PROBE_EVERY - Duration::from_secs(1);
    assert!(watched.at(before_due, SUSPICIOUS, Probe::Clear));
    assert_eq!(watched.asked.get(), 1, "not probed on every sample");
    assert!(!watched.at(BLOCKED_AFTER + PROBE_EVERY, SUSPICIOUS, Probe::Clear));
    assert_eq!(watched.asked.get(), 2);
}

#[test]
fn a_probe_that_heard_nothing_keeps_the_last_answer() {
    let mut watched = Watched::new();
    watched.at(Duration::ZERO, SUSPICIOUS, Probe::Unknown);
    assert!(!watched.at(BLOCKED_AFTER, SUSPICIOUS, Probe::Unknown));
    assert!(watched.at(BLOCKED_AFTER + PROBE_EVERY, SUSPICIOUS, Probe::Blocked));
    assert!(watched.at(BLOCKED_AFTER + PROBE_EVERY * 2, SUSPICIOUS, Probe::Unknown));
}

#[test]
fn one_connected_peer_clears_the_verdict_and_restarts_the_grace() {
    let mut watched = Watched::new();
    watched.at(Duration::ZERO, SUSPICIOUS, Probe::Blocked);
    assert!(watched.at(BLOCKED_AFTER, SUSPICIOUS, Probe::Blocked));
    let connected = Sample {
        peers: Some(1),
        ..SUSPICIOUS
    };
    assert!(!watched.at(BLOCKED_AFTER, connected, Probe::Blocked));
    assert!(!watched.at(BLOCKED_AFTER * 3 / 2, SUSPICIOUS, Probe::Blocked));
    assert_eq!(watched.asked.get(), 1);
    assert!(watched.at(BLOCKED_AFTER * 5 / 2, SUSPICIOUS, Probe::Blocked));
}

/// The follower replaces the node when the network changes, and a new node
/// has no peers yet: that silence is not the VPN's doing.
#[test]
fn a_replaced_node_gets_the_grace_again() {
    let mut watched = Watched::new();
    watched.at(Duration::ZERO, SUSPICIOUS, Probe::Blocked);
    let replaced = Sample {
        born_ms: 7,
        ..SUSPICIOUS
    };
    assert!(!watched.at(BLOCKED_AFTER, replaced, Probe::Blocked));
    assert_eq!(watched.asked.get(), 0);
    assert!(watched.at(BLOCKED_AFTER * 2, replaced, Probe::Blocked));
}

/// Each fact alone is ordinary: an outage without a bypass, a bypass with
/// no VPN, and a node that is not running say nothing of a VPN, and none of
/// them sends a probe.
#[test]
fn an_outage_that_is_not_the_bypass_is_never_probed_or_blamed_on_the_vpn() {
    for sample in [
        Sample {
            bound: false,
            ..SUSPICIOUS
        },
        Sample {
            vpn_owns_route: false,
            ..SUSPICIOUS
        },
        Sample {
            peers: None,
            ..SUSPICIOUS
        },
    ] {
        let mut watched = Watched::new();
        assert!(!watched.at(Duration::ZERO, sample, Probe::Blocked));
        assert!(
            !watched.at(BLOCKED_AFTER * 4, sample, Probe::Blocked),
            "{sample:?}"
        );
        assert_eq!(watched.asked.get(), 0, "{sample:?}");
    }
}

#[test]
fn the_published_verdict_follows_the_observation() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut watch = BlockedWatch::default();
    let start = Instant::now();
    watch.observe(SUSPICIOUS, start, || Probe::Blocked);
    assert!(!is_blocked());
    assert!(watch.observe(SUSPICIOUS, start + BLOCKED_AFTER, || Probe::Blocked));
    assert!(is_blocked());
    let unbound = Sample {
        bound: false,
        ..SUSPICIOUS
    };
    assert!(!watch.observe(unbound, start + BLOCKED_AFTER, || Probe::Blocked));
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
