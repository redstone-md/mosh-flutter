//! Real-network scenarios: a network for each, and how long each took.

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

static LAN: Mutex<()> = Mutex::new(());
thread_local! {
    static SCOPE: Cell<u64> = const { Cell::new(0) };
    static LOOPBACK_TOR: Cell<bool> = const { Cell::new(false) };
}

/// The network of the scenario this thread runs: its peers find only each
/// other through the local tracker.
pub(super) fn network_scope() -> u64 {
    SCOPE.with(Cell::get)
}

/// How the scenario's workers run Tor: kept down (`off`), or the loopback
/// stand-in (`loopback`) whose onions only this scenario's peers share.
pub(super) fn tor_env(scope: u64) -> [(&'static str, String); 2] {
    let mode = if LOOPBACK_TOR.with(Cell::get) {
        "loopback"
    } else {
        "off"
    };
    [
        ("MOSH_TEST_TOR", mode.to_string()),
        (
            "MOSH_TEST_ONION_DIR",
            onion_dir(scope).to_string_lossy().into_owned(),
        ),
    ]
}

fn onion_dir(scope: u64) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mosh-test-onions-{scope}"))
}

/// A scenario whose peers reach each other's .onion addresses over the
/// loopback stand-in for Tor, so contact requests and anonymous chats cross
/// between the processes without the live network.
#[allow(
    dead_code,
    reason = "Only the contact scenarios run Tor on the loopback stand-in"
)]
pub fn isolated_network_scenario_over_loopback_tor() -> NetworkScenario {
    let scenario = isolated_network_scenario();
    LOOPBACK_TOR.with(|loopback| loopback.set(true));
    scenario
}

/// Starts a scenario on a network of its own. Under the local tracker of
/// `scripts/moss-test.mjs` its peers find only each other, so scenarios run
/// side by side. Without the tracker they share the machine's LAN discovery
/// and take turns.
pub fn isolated_network_scenario() -> NetworkScenario {
    let shared_discovery = std::env::var_os("MOSH_TEST_TRACKER_URL").is_none();
    let turn = shared_discovery.then(|| LAN.lock().unwrap_or_else(|error| error.into_inner()));
    SCOPE.with(|scope| scope.set(rand::random()));
    LOOPBACK_TOR.with(|loopback| loopback.set(false));
    super::host::watch();
    NetworkScenario {
        _turn: turn,
        started: Instant::now(),
    }
}

/// Lives as long as its scenario, then says how long that was. The test
/// harness prints a test's time only past a minute, and counts the wait for
/// a turn into it.
pub struct NetworkScenario {
    _turn: Option<MutexGuard<'static, ()>>,
    started: Instant,
}

impl Drop for NetworkScenario {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(onion_dir(network_scope()));
        let thread = std::thread::current();
        super::say(format_args!(
            "scenario {} took {:.1}s",
            thread.name().unwrap_or("unnamed"),
            self.started.elapsed().as_secs_f64()
        ));
    }
}
