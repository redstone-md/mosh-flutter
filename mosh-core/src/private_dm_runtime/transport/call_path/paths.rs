//! The call paths of one installation: per counterpart, its rendezvous, the
//! route to the other side's, and whether both users agreed to go direct.
//! Opening either blocks for seconds, so it runs as a job (`jobs.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::fast::{accept_gift, hear_ask, payer, token_signals, FAST_PAYLOAD};
use super::jobs::{lock, open_rendezvous, open_route, run, Job, JobContext, Side};
pub use super::path::Facts;
use super::path::{Carrier, Leg, Path, ROUTE_ATTEMPTS};
use super::{CallOnion, CallRoute, CallRouteKind, FastTokens, PathSignal};
use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
use crate::private_dm_runtime::transport::routed::Clock;
use crate::private_dm_runtime::transport::{DmTransport, PeerTransport};

/// How often a side repeats what it told, since signalling may be lost.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(5);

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
            let path = paths.entry(peer.clone()).or_default();
            path.anonymous |= facts.anonymous;
            (path.max, path.may_ask) = (facts.max, facts.may_ask);
            if path.anonymous && !path.direct() {
                jobs.extend(self.open_missing(peer, path));
            }
            announce(path, self.tokens.as_ref(), (self.clock)(), local_node)
        };
        jobs.into_iter().for_each(run);
        signals
    }

    fn open_missing(&self, peer: &AccountId, path: &mut Path) -> Option<Job> {
        let Some(onion) = &self.onion else {
            path.local = Leg::Failed;
            return None;
        };
        if path.yields_relay() {
            path.local = Leg::Idle;
            path.local_generation += 1;
        }
        match (&path.local, &path.remote) {
            (Leg::Idle, remote) => {
                let job = self.job(peer, path, onion, Side::Local);
                path.local = Leg::Opening;
                Some(open_rendezvous(job, remote.clone()))
            }
            (Leg::Ready(local), Some(remote)) if local.relay() != remote.relay() => {
                let retry = path.route == Leg::Failed && path.route_attempts < ROUTE_ATTEMPTS;
                if path.route != Leg::Idle && !retry {
                    return None;
                }
                let remote = remote.clone();
                let job = self.job(peer, path, onion, Side::Route);
                path.route = Leg::Opening;
                Some(open_route(job, remote))
            }
            _ => None,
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
                path.peer_node = Some(node);
                if let Some(node) = path.agreed_node() {
                    learn(node);
                }
            }
            PathSignal::Onion(_) => {}
            PathSignal::NeedTokens => hear_ask(path, self.tokens.as_ref()),
            PathSignal::Gift(tokens) => accept_gift(path, tokens, self.tokens.as_ref()),
        }
    }

    /// This side's user agreed to go direct; the peer's node, if it told
    /// one, is learned through `learn`.
    pub fn agree_direct(&self, peer: &AccountId, learn: impl FnOnce(NodeAddress)) {
        let mut paths = self.lock();
        let Some(path) = paths.get_mut(peer) else {
            return;
        };
        path.agreed = true;
        path.announced = None;
        if let Some(node) = path.agreed_node() {
            learn(node);
        }
    }

    /// Forgets the call. Answers whether this side's user agreed to show
    /// its node, which then has to move.
    pub fn end(&self, peer: &AccountId) -> bool {
        let ended = self.lock().remove(peer);
        if let (Some(_), Some(onion)) = (&ended, &self.onion) {
            onion.close(peer);
        }
        ended.is_some_and(|path| path.agreed)
    }

    /// Sends one packet the way the call allows: over the onion while it is
    /// anonymous, direct once both users agreed, or direct as before when
    /// neither side asked for anonymity and `direct_allowed`.
    pub fn send(
        &self,
        peer: &AccountId,
        packet: &[u8],
        direct: &dyn DmTransport,
        direct_allowed: bool,
    ) -> Result<(), String> {
        let (anonymous, both_agreed, onion_open, largest) = {
            let paths = self.lock();
            let path = paths.get(peer);
            (
                path.is_some_and(|path| path.anonymous),
                path.is_some_and(Path::direct),
                path.is_some_and(|path| matches!(path.route, Leg::Ready(_))),
                path.map_or(ONION_PAYLOAD[0], largest_onion_packet),
            )
        };
        if anonymous && !both_agreed && packet.len() > largest {
            return Err("the packet is too large for the onion".into());
        }
        let (carrier, sent) = match (anonymous, both_agreed, onion_open) {
            (false, ..) if direct_allowed => {
                (Carrier::Direct, direct.send_call_packet(peer, packet))
            }
            (false, ..) => (Carrier::Direct, Err(NO_ANONYMOUS_PATH.into())),
            (true, true, _) => (Carrier::Direct, direct.send_call_packet(peer, packet)),
            (true, false, true) => (Carrier::Onion, self.send_onion(peer, packet)),
            (true, false, false) => (Carrier::Onion, Err(NO_PATH_YET.into())),
        };
        if let Some(path) = self.lock().get_mut(peer) {
            path.carrier = sent.is_ok().then_some(carrier);
        }
        sent
    }

    fn send_onion(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let onion = self.onion.as_ref().ok_or(NO_PATH_YET)?;
        let sent = onion.send(peer, packet);
        if sent.is_err() {
            if let Some(path) = self.lock().get_mut(peer) {
                path.route = Leg::Failed;
                path.fast = false;
                path.route_attempts += 1;
                path.route_generation += 1;
            }
        }
        sent
    }

    /// The path as the header shows it, from what carried the last packet.
    pub fn route(&self, peer: &AccountId, direct: &dyn DmTransport) -> CallRoute {
        let (carrier, failed, ask_direct, hops, waits, fast) = {
            let paths = self.lock();
            let Some(path) = paths.get(peer) else {
                return CallRoute::default();
            };
            let failed = path.anonymous && path.failed() && !path.direct();
            let hops = match &path.route {
                Leg::Ready(hops) => hops.clone(),
                _ => Vec::new(),
            };
            let fast = path.fast && path.carrier == Some(Carrier::Onion);
            (path.carrier, failed, path.asks(), hops, path.waits(), fast)
        };
        let (kind, relays) = match carrier {
            Some(Carrier::Onion) => (
                CallRouteKind::Onion,
                hops.into_iter().map(Into::into).collect(),
            ),
            Some(Carrier::Direct) if direct.reach(peer) == PeerTransport::Relayed => {
                (CallRouteKind::Relayed, Vec::new())
            }
            Some(Carrier::Direct) => (CallRouteKind::Direct, Vec::new()),
            None if failed => (CallRouteKind::Failed, Vec::new()),
            None => (CallRouteKind::Connecting, Vec::new()),
        };
        CallRoute {
            kind,
            relays,
            ask_direct,
            waits,
            fast,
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
/// user agreed. Repeated now and then.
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
        signals.extend(token_signals(path, tokens));
    }
    if let Some(node) = path.agreed.then(local_node).flatten() {
        signals.push(PathSignal::Direct(node));
    }
    if !signals.is_empty() {
        path.announced = Some(now);
    }
    signals
}
