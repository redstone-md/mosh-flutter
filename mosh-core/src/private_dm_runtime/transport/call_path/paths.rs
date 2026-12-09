//! The call paths of one installation: per counterpart, its rendezvous, the
//! route to the other side's, and whether both users agreed to go direct.
//! Opening either blocks for seconds, so it runs as a job (`jobs.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::fast::{accept_gift, hear_ask, payer, token_signals, FAST_PAYLOAD};
use super::jobs::{
    lock, open_rendezvous, open_route, renew_rendezvous, run, Job, JobContext, Side,
};
pub use super::path::Facts;
use super::path::{Carrier, Leg, Path};
use super::watch::RETIRE_EVERY;
use super::{CallOnion, CallRoute, CallRouteKind, FastTokens, PathSignal};
use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
use crate::private_dm_runtime::transport::routed::Clock;
use crate::private_dm_runtime::transport::{DmTransport, PeerTransport};

/// How often a side repeats what it told, since signalling may be lost.
pub(crate) const ANNOUNCE_EVERY: Duration = Duration::from_secs(5);

/// The largest packet a rendezvous route carries over two relays and over
/// three, as Moss's `MaxOnionRendezvousPayload` counts it. A larger one is
/// dropped; it does not break the route.
const ONION_PAYLOAD: [usize; 2] = [1785, 1720];

const NO_PATH_YET: &str = "the anonymous call path is not open yet";
const NO_ANONYMOUS_PATH: &str = "this contact gets no direct path";

pub(super) type Table = Arc<Mutex<HashMap<AccountId, Path>>>;

pub struct CallPaths {
    onion: Option<Arc<dyn CallOnion>>,
    /// What pays fast relays.
    tokens: Arc<dyn FastTokens>,
    paths: Table,
    /// When a side last told something; repeats wait on it.
    clock: Clock,
    /// When a renewal last retired this node's guard (`watch.rs`).
    retired: Mutex<Option<Instant>>,
}

impl CallPaths {
    pub fn new(
        onion: Option<Arc<dyn CallOnion>>,
        tokens: Arc<dyn FastTokens>,
        clock: Clock,
    ) -> Self {
        Self {
            onion,
            tokens,
            paths: Arc::default(),
            clock,
            retired: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<AccountId, Path>> {
        lock(&self.paths)
    }

    /// Opens what the call with `peer` is missing and returns what to tell
    /// it. `local_node` reads this side's node, told once its user agreed.
    pub fn step(
        &self,
        peer: &AccountId,
        facts: Facts,
        local_node: impl FnOnce() -> Option<NodeAddress>,
    ) -> Vec<PathSignal> {
        let mut jobs = Vec::new();
        let signals = {
            let mut paths = self.lock();
            let now = (self.clock)();
            let path = paths.entry(peer.clone()).or_default();
            path.anonymous |= facts.anonymous;
            (path.max, path.may_ask) = (facts.max, facts.may_ask);
            // "Always anonymous" turned on mid-call takes back a direct
            // call the user agreed to.
            if !facts.may_ask {
                path.withdraw();
            }
            if path.over_onion() {
                let job = self.renew_local(peer, path, now);
                jobs.extend(job.or_else(|| self.open_missing(peer, path, now)));
            }
            announce(path, self.tokens.as_ref(), now, local_node)
        };
        jobs.into_iter().for_each(run);
        signals
    }

    /// The job that renews this side's rendezvous, where nothing from the
    /// other side arrives, away from the other side's; it retires the
    /// guard when no call did for a while (`watch.rs`).
    fn renew_local(&self, peer: &AccountId, path: &mut Path, now: Instant) -> Option<Job> {
        let onion = self.onion.as_ref()?;
        if !path.renews_local() {
            return None;
        }
        let job = self.job(peer, path, onion, Side::Local);
        let open = open_rendezvous(job, path.remote.clone());
        path.renew(now);
        let retires = self.retires(now);
        Some(renew_rendezvous(
            Arc::clone(onion),
            peer.clone(),
            retires,
            open,
        ))
    }

    /// Whether a renewal at `now` retires the guard: none did for
    /// [`RETIRE_EVERY`].
    fn retires(&self, now: Instant) -> bool {
        let mut retired = self
            .retired
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let due = retired.is_none_or(|at| now.saturating_duration_since(at) >= RETIRE_EVERY);
        if due {
            *retired = Some(now);
        }
        due
    }

    /// The job that opens what the path lacks now: its rendezvous, else
    /// the route to the other side's. A refused one opens again after a
    /// pause for as long as the call lasts (`tries.rs`).
    fn open_missing(&self, peer: &AccountId, path: &mut Path, now: Instant) -> Option<Job> {
        let Some(onion) = &self.onion else {
            path.without_onion();
            return None;
        };
        if path.yields_relay() {
            path.yield_relay();
        }
        match (&path.local, &path.remote) {
            (Leg::Ready(local), Some(remote)) if local.relay() != remote.relay() => {
                let remote = remote.clone();
                if !path.opens_route(now) {
                    return None;
                }
                let job = self.job(peer, path, onion, Side::Route);
                path.route = Leg::Opening;
                Some(open_route(job, remote))
            }
            (Leg::Ready(_), _) => None,
            (_, remote) => {
                let remote = remote.clone();
                if !path.opens_local(now) {
                    return None;
                }
                let job = self.job(peer, path, onion, Side::Local);
                path.local = Leg::Opening;
                Some(open_rendezvous(job, remote))
            }
        }
    }

    fn job(
        &self,
        peer: &AccountId,
        path: &Path,
        onion: &Arc<dyn CallOnion>,
        side: Side,
    ) -> JobContext {
        JobContext {
            paths: Arc::clone(&self.paths),
            onion: Arc::clone(onion),
            tokens: payer(path, &self.tokens),
            peer: peer.clone(),
            generation: path.generation(side),
            clock: Arc::clone(&self.clock),
            side,
            max: path.max,
        }
    }

    /// Takes what `peer` said about its path. A rendezvous makes the call
    /// anonymous for this side too; a node is learned through `learn` once
    /// this side's user agreed as well.
    pub fn receive(&self, peer: &AccountId, signal: PathSignal, learn: impl FnOnce(NodeAddress)) {
        let mut paths = self.lock();
        let path = paths.entry(peer.clone()).or_default();
        match signal {
            PathSignal::Onion(remote) if path.remote.as_ref() != Some(&remote) => {
                path.anonymous = true;
                path.remote = Some(remote);
                path.restart_route();
            }
            PathSignal::Direct(node) => {
                if path.peer_node.is_none() {
                    path.announced = None;
                }
                path.peer_withdrawn = false;
                path.peer_node = Some(node);
                if let Some(node) = path.agreed_node() {
                    learn(node);
                }
            }
            PathSignal::Onion(_) => {}
            PathSignal::NeedTokens => hear_ask(path, self.tokens.as_ref()),
            PathSignal::Gift(tokens) => accept_gift(path, tokens, self.tokens.as_ref()),
            PathSignal::Withdraw => path.peer_withdrew(),
        }
    }

    /// This side's user agreed to go direct; the peer's node, if it told
    /// one, is learned through `learn`.
    pub fn agree_direct(&self, peer: &AccountId, learn: impl FnOnce(NodeAddress)) {
        let mut paths = self.lock();
        let Some(path) = paths.get_mut(peer) else {
            return;
        };
        (path.agreed, path.withdrawn) = (true, false);
        path.announced = None;
        if let Some(node) = path.agreed_node() {
            learn(node);
        }
    }

    /// This side runs a new node, and the rendezvous its old one held are
    /// gone with it: every call opens its own anew and tells it.
    pub fn node_moved(&self) {
        self.lock().values_mut().for_each(Path::restart_local);
    }

    /// Forgets the call. When this side's user agreed to show its node,
    /// `move_node` moves it, off this thread like the path's other
    /// blocking work.
    pub fn end(&self, peer: &AccountId, move_node: impl FnOnce() + Send + 'static) {
        let ended = self.lock().remove(peer);
        if let (Some(_), Some(onion)) = (&ended, &self.onion) {
            onion.close(peer);
        }
        if ended.is_some_and(|path| path.agreed) {
            run(Box::new(move_node));
        }
    }
}

/// The largest packet the call's open route carries.
fn largest_onion_packet(path: &Path) -> usize {
    match path.fast {
        true => FAST_PAYLOAD,
        false => ONION_PAYLOAD[usize::from(path.max)],
    }
}

/// What to tell the other side now: this side's rendezvous and what it
/// asks or gives in tokens while the call is anonymous, its node once its
/// user agreed unless the other side withdrew, and that it took the
/// agreement back. Repeated now and then.
fn announce(
    path: &mut Path,
    tokens: &dyn FastTokens,
    now: Instant,
    local_node: impl FnOnce() -> Option<NodeAddress>,
) -> Vec<PathSignal> {
    if path
        .announced
        .is_some_and(|at| now.saturating_duration_since(at) < ANNOUNCE_EVERY)
    {
        return Vec::new();
    }
    let mut signals = Vec::new();
    if let (true, Leg::Ready(local)) = (path.anonymous, &path.local) {
        signals.push(PathSignal::Onion(local.clone()));
    }
    if path.anonymous {
        signals.extend(token_signals(path, tokens, now));
    }
    let tells_node = path.agreed && !path.peer_withdrawn;
    if let Some(node) = tells_node.then(local_node).flatten() {
        signals.push(PathSignal::Direct(node));
    }
    if path.withdrawn {
        signals.push(PathSignal::Withdraw);
    }
    if !signals.is_empty() {
        path.announced = Some(now);
    }
    signals
}

#[path = "carriage.rs"]
mod carriage;
