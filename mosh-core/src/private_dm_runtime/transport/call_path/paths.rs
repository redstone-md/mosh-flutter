//! The call paths of one installation: per counterpart, its rendezvous, the
//! route to the other side's, and whether both users agreed to go direct.
//! Opening either blocks for seconds, so it runs as a job (`jobs.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::jobs::{lock, open_rendezvous, open_route, run, Job, JobContext, Side};
use super::{CallOnion, CallRoute, CallRouteKind, OnionHop, PathSignal, RendezvousAddress};
use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
use crate::private_dm_runtime::transport::{DmTransport, PeerTransport};

/// How often a side repeats what it told, since signalling may be lost.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(5);
/// Route attempts before the anonymous path counts as failed: Moss draws
/// new relays each time.
const ROUTE_ATTEMPTS: u8 = 2;

/// The largest packet a rendezvous route carries over two relays and over
/// three, as Moss's `MaxOnionRendezvousPayload` counts it. A larger one is
/// dropped; it does not break the route.
const ONION_PAYLOAD: [usize; 2] = [1785, 1720];

const NO_PATH_YET: &str = "the anonymous call path is not open yet";
const NO_ANONYMOUS_PATH: &str = "this contact gets no direct path";

/// What the route policy says about a call with one counterpart now.
#[derive(Debug, Clone, Copy)]
pub struct Facts {
    /// This side must not show the counterpart its address.
    pub anonymous: bool,
    /// Three relays of distinct operators.
    pub max: bool,
    /// The user may be asked to go direct ("always anonymous" is off).
    pub may_ask: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Leg<T> {
    #[default]
    Idle,
    Opening,
    Ready(T),
    Failed,
}

/// What carried the last packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carrier {
    Direct,
    Onion,
}

#[derive(Debug, Default)]
pub(super) struct Path {
    /// Bumped whenever the rendezvous or the route starts over; a job for
    /// an older one is stale.
    local_generation: u64,
    route_generation: u64,
    /// Either side wants it; then only the onion, or a direct path both
    /// users agreed to, carries media.
    anonymous: bool,
    max: bool,
    may_ask: bool,
    local: Leg<RendezvousAddress>,
    remote: Option<RendezvousAddress>,
    /// The open route's relays, read once it opened.
    route: Leg<Vec<OnionHop>>,
    route_attempts: u8,
    /// This side's user agreed to a direct call.
    agreed: bool,
    /// The other side agreed and told its node, which this side learns
    /// only once its own user agreed too.
    peer_node: Option<NodeAddress>,
    carrier: Option<Carrier>,
    announced: Option<Instant>,
}

impl Path {
    fn failed(&self) -> bool {
        self.local == Leg::Failed
            || (self.route == Leg::Failed && self.route_attempts >= ROUTE_ATTEMPTS)
    }

    /// The user has to answer: the anonymous path failed, or the other
    /// side agreed to go direct and this one has not.
    fn asks(&self) -> bool {
        self.anonymous
            && self.may_ask
            && !self.agreed
            && (self.failed() || self.peer_node.is_some())
    }

    fn direct(&self) -> bool {
        self.agreed && self.peer_node.is_some()
    }

    /// See [`CallRoute::waits`].
    fn waits(&self) -> bool {
        self.anonymous
            && !self.direct()
            && self.carrier.is_none()
            && (self.may_ask || !self.failed())
    }

    /// The peer's node, once both users agreed to show theirs.
    fn agreed_node(&self) -> Option<NodeAddress> {
        self.peer_node.clone().filter(|_| self.agreed)
    }

    pub(super) fn generation(&self, side: Side) -> u64 {
        match side {
            Side::Local => self.local_generation,
            Side::Route => self.route_generation,
        }
    }

    /// What came of opening this side's rendezvous; it is told anew.
    pub(super) fn rendezvous_opened(&mut self, opened: Option<RendezvousAddress>) {
        self.local = opened.map_or(Leg::Failed, Leg::Ready);
        self.announced = None;
    }

    pub(super) fn route_opened(&mut self, opened: Option<Vec<OnionHop>>) {
        match opened {
            Some(hops) => {
                self.route_attempts = 0;
                self.route = Leg::Ready(hops);
            }
            None => {
                self.route_attempts += 1;
                self.route = Leg::Failed;
            }
        }
    }

    /// Both sides chose one relay, which would then see both: the side
    /// with the greater address moves.
    fn yields_relay(&self) -> bool {
        match (&self.local, &self.remote) {
            (Leg::Ready(local), Some(remote)) => local.relay() == remote.relay() && local > remote,
            _ => false,
        }
    }
}

pub(super) type Table = Arc<Mutex<HashMap<AccountId, Path>>>;

pub struct CallPaths {
    onion: Option<Arc<dyn CallOnion>>,
    paths: Table,
}

impl CallPaths {
    pub fn new(onion: Option<Arc<dyn CallOnion>>) -> Self {
        Self {
            onion,
            paths: Arc::default(),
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
            announce(path, local_node)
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
                path.route = Leg::Idle;
                path.route_attempts = 0;
                path.route_generation += 1;
                path.announced = None;
                path.carrier = None;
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
        let (anonymous, both_agreed, onion_open, max) = {
            let paths = self.lock();
            let path = paths.get(peer);
            (
                path.is_some_and(|path| path.anonymous),
                path.is_some_and(Path::direct),
                path.is_some_and(|path| matches!(path.route, Leg::Ready(_))),
                path.is_some_and(|path| path.max),
            )
        };
        if anonymous && !both_agreed && packet.len() > ONION_PAYLOAD[usize::from(max)] {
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
                path.route_attempts += 1;
                path.route_generation += 1;
            }
        }
        sent
    }

    /// The path as the header shows it, from what carried the last packet.
    pub fn route(&self, peer: &AccountId, direct: &dyn DmTransport) -> CallRoute {
        let (carrier, failed, ask_direct, hops, waits) = {
            let paths = self.lock();
            let Some(path) = paths.get(peer) else {
                return CallRoute::default();
            };
            let failed = path.anonymous && path.failed() && !path.direct();
            let hops = match &path.route {
                Leg::Ready(hops) => hops.clone(),
                _ => Vec::new(),
            };
            (path.carrier, failed, path.asks(), hops, path.waits())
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
        }
    }
}

/// What to tell the other side now: this side's rendezvous while the call
/// is anonymous, its node once its user agreed. Repeated now and then.
fn announce(path: &mut Path, local_node: impl FnOnce() -> Option<NodeAddress>) -> Vec<PathSignal> {
    if path
        .announced
        .is_some_and(|at| at.elapsed() < ANNOUNCE_EVERY)
    {
        return Vec::new();
    }
    let mut signals = Vec::new();
    if let (true, Leg::Ready(local)) = (path.anonymous, &path.local) {
        signals.push(PathSignal::Onion(local.clone()));
    }
    if let Some(node) = path.agreed.then(local_node).flatten() {
        signals.push(PathSignal::Direct(node));
    }
    if !signals.is_empty() {
        path.announced = Some(Instant::now());
    }
    signals
}
