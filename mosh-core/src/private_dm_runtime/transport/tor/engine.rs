//! When Tor runs (MOSH-177): only while something needs it and the app may
//! use the network for it.
//!
//! Nothing starts Tor until it is demanded: an anonymous chat, a contact
//! route or the "always anonymous" switch. A user that needs Tor only for a
//! while, such as a wake tunnel, holds it instead, and Tor that nothing
//! demanded stops once the last hold is let go. A phone also allows it only
//! while Mosh is on screen or handles a push, and Android while it waits in
//! the background with a room that only Tor reaches; leaving otherwise
//! stops it, and coming back starts it again from the warm state dirs with
//! the same onion addresses. Stopping drops the tokio runtime, which takes
//! arti, every onion service and every stream with it.

use std::sync::{Arc, Mutex};

use tokio::runtime::{Handle, Runtime};

use super::{lock, Shared, TorDirs, TorPhase, TorStatus};

/// What runs on a fresh runtime when Tor starts: arti and the onion
/// services. Tests start nothing.
pub(super) type Launch = Arc<dyn Fn(Arc<Shared>, TorDirs, &Handle) + Send + Sync>;

struct State {
    runtime: Option<Runtime>,
    wanted: bool,
    holds: usize,
    allowed: bool,
    /// Android waits in the background with a room only Tor reaches.
    waiting: bool,
}

pub(super) struct Engine {
    state: Mutex<State>,
    launch: Launch,
}

impl Engine {
    pub(super) fn new(launch: Launch) -> Self {
        Self {
            state: Mutex::new(State {
                runtime: None,
                wanted: false,
                holds: 0,
                allowed: true,
                waiting: false,
            }),
            launch,
        }
    }

    pub(super) fn demand(&self, shared: &Arc<Shared>, dirs: &TorDirs) {
        self.change(shared, dirs, |state| state.wanted = true);
    }

    pub(super) fn allow(&self, allowed: bool, shared: &Arc<Shared>, dirs: &TorDirs) {
        self.change(shared, dirs, |state| state.allowed = allowed);
    }

    pub(super) fn wait(&self, waiting: bool, shared: &Arc<Shared>, dirs: &TorDirs) {
        self.change(shared, dirs, |state| state.waiting = waiting);
    }

    /// Wants Tor until the returned hold is dropped.
    pub(super) fn hold(self: &Arc<Self>, shared: &Arc<Shared>, dirs: &TorDirs) -> Hold {
        self.change(shared, dirs, |state| state.holds += 1);
        Hold {
            engine: Arc::clone(self),
            shared: Arc::clone(shared),
            dirs: dirs.clone(),
        }
    }

    /// Stops a running Tor and starts it again, to take a changed config.
    pub(super) fn restart(&self, shared: &Arc<Shared>, dirs: &TorDirs) {
        let mut state = lock(&self.state);
        if let Some(runtime) = state.runtime.take() {
            runtime.shutdown_background();
            shared.stopped();
        }
        self.apply(&mut state, shared, dirs);
    }

    /// Whether something wants Tor for good, beyond any hold.
    pub(super) fn demanded(&self) -> bool {
        lock(&self.state).wanted
    }

    fn change(&self, shared: &Arc<Shared>, dirs: &TorDirs, edit: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        edit(&mut state);
        self.apply(&mut state, shared, dirs);
    }

    /// The running runtime, to put a task on.
    pub(super) fn handle(&self) -> Option<Handle> {
        lock(&self.state)
            .runtime
            .as_ref()
            .map(|runtime| runtime.handle().clone())
    }

    fn apply(&self, state: &mut State, shared: &Arc<Shared>, dirs: &TorDirs) {
        let may = state.allowed || state.waiting;
        let run = (state.wanted || state.holds > 0) && may && !isolated_test_run();
        match (run, state.runtime.take()) {
            (true, None) => match build_runtime() {
                Ok(runtime) => {
                    shared.set_status(TorStatus::of(TorPhase::Starting));
                    (self.launch)(Arc::clone(shared), dirs.clone(), runtime.handle());
                    shared.redial(runtime.handle());
                    state.runtime = Some(runtime);
                }
                Err(error) => shared.set_status(TorStatus::failed(error.to_string())),
            },
            (false, Some(runtime)) => {
                runtime.shutdown_background();
                shared.stopped();
            }
            (_, kept) => state.runtime = kept,
        }
    }
}

/// Keeps Tor wanted while it lives ([`Engine::hold`]).
pub(super) struct Hold {
    engine: Arc<Engine>,
    shared: Arc<Shared>,
    dirs: TorDirs,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.engine
            .change(&self.shared, &self.dirs, |state| state.holds -= 1);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(runtime) = lock(&self.state).runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn build_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("mosh-tor")
        .enable_all()
        .build()
}

/// Debug test runs set `MOSH_TEST_TOR=off` so that no scenario reaches the
/// live Tor network; release builds never read it.
fn isolated_test_run() -> bool {
    cfg!(debug_assertions) && std::env::var("MOSH_TEST_TOR").as_deref() == Ok("off")
}

#[cfg(test)]
mod tests {
    use super::super::TorDmTransport;
    use super::*;
    use crate::private_dm_runtime::transport::DmTransport;
    use crate::test_temp_directory::TempDirectory;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn transport(dir: &TempDirectory) -> (Arc<TorDmTransport>, Arc<AtomicUsize>) {
        let starts = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&starts);
        let launch: Launch = Arc::new(move |_, _, _| {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        (
            TorDmTransport::with_launch(TorDirs::under(dir.path()), launch),
            starts,
        )
    }

    #[test]
    fn tor_stays_down_until_something_needs_it_and_knows_its_onion_meanwhile() {
        let dir = TempDirectory::new("mosh-tor-engine-idle");
        let (tor, starts) = transport(&dir);
        assert!(tor.local_onion().is_some());
        assert_eq!(tor.status().phase, TorPhase::Idle);
        assert_eq!(starts.load(Ordering::SeqCst), 0);

        tor.demand();
        tor.demand();
        assert_eq!(tor.status().phase, TorPhase::Starting);
        assert_eq!(starts.load(Ordering::SeqCst), 1);
    }

    // Regression: an anonymous chat arrives over Tor alone, and a phone
    // that waited in the background stopped Tor, so nothing arrived.
    #[test]
    fn a_phone_waiting_for_a_tor_only_room_keeps_tor_in_the_background() {
        let dir = TempDirectory::new("mosh-tor-engine-waiting");
        let (tor, starts) = transport(&dir);
        tor.demand();
        tor.set_waiting(true);

        tor.set_allowed(false);
        assert_eq!(tor.status().phase, TorPhase::Starting, "kept running");
        assert_eq!(starts.load(Ordering::SeqCst), 1, "not restarted");

        tor.set_waiting(false);
        assert_eq!(
            tor.status().phase,
            TorPhase::Idle,
            "the last such room went"
        );
    }

    // A phone that does not wait in the background runs Tor only in the
    // foreground or while it handles a push.
    #[test]
    fn leaving_the_foreground_stops_tor_and_coming_back_starts_it_again() {
        let dir = TempDirectory::new("mosh-tor-engine-foreground");
        let (tor, starts) = transport(&dir);
        tor.demand();
        let onion = tor.local_onion();

        tor.set_allowed(false);
        assert_eq!(tor.status().phase, TorPhase::Idle);
        tor.demand();
        assert_eq!(
            tor.status().phase,
            TorPhase::Idle,
            "nothing starts it in the background"
        );

        tor.set_allowed(true);
        assert_eq!(tor.status().phase, TorPhase::Starting);
        assert_eq!(starts.load(Ordering::SeqCst), 2);
        assert_eq!(tor.local_onion(), onion, "the same address after a restart");
    }

    // A tunnel needs Tor only while its connection lasts.
    #[test]
    fn a_hold_runs_tor_only_while_it_lives_and_never_stops_a_demanded_one() {
        let dir = TempDirectory::new("mosh-tor-engine-hold");
        let (tor, starts) = transport(&dir);
        let hold = tor.engine.hold(&tor.shared, &tor.dirs);
        assert_eq!(tor.status().phase, TorPhase::Starting);
        drop(hold);
        assert_eq!(tor.status().phase, TorPhase::Idle);

        let hold = tor.engine.hold(&tor.shared, &tor.dirs);
        tor.demand();
        drop(hold);
        assert_eq!(tor.status().phase, TorPhase::Starting, "still demanded");
        assert_eq!(starts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_hold_in_the_background_starts_nothing() {
        let dir = TempDirectory::new("mosh-tor-engine-hold-background");
        let (tor, starts) = transport(&dir);
        tor.set_allowed(false);
        let hold = tor.engine.hold(&tor.shared, &tor.dirs);
        assert_eq!(tor.status().phase, TorPhase::Idle);
        assert!(tor.tunnel("wake.test".into(), 443).is_err());
        drop(hold);
        tor.set_allowed(true);
        assert_eq!(tor.status().phase, TorPhase::Idle, "nothing wants it");
        assert_eq!(starts.load(Ordering::SeqCst), 0);
    }

    // A tunnel waits out only a start it caused; a Tor that failed is let
    // go again.
    #[test]
    fn a_tunnel_waits_only_for_a_tor_nothing_else_demands() {
        let dir = TempDirectory::new("mosh-tor-engine-tunnel-wait");
        let (tor, _) = transport(&dir);
        tor.demand();
        assert_eq!(tor.status().phase, TorPhase::Starting);
        let asked = std::time::Instant::now();
        assert!(tor.tunnel("wake.test".into(), 443).is_err());
        assert!(
            asked.elapsed() < std::time::Duration::from_secs(5),
            "at once"
        );

        let dir = TempDirectory::new("mosh-tor-engine-tunnel-failed");
        let fails: Launch =
            Arc::new(|shared, _, _| shared.set_status(TorStatus::failed("no network".into())));
        let tor = TorDmTransport::with_launch(TorDirs::under(dir.path()), fails);
        assert_eq!(
            tor.tunnel("wake.test".into(), 443),
            Err("tor failed: no network".to_string())
        );
        assert_eq!(tor.status().phase, TorPhase::Idle);
    }
}
