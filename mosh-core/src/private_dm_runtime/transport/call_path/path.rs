//! One call's path: its rendezvous, the route to the other side's, and
//! whether both users agreed to go direct. `paths.rs` drives it.

use std::time::Instant;

use super::jobs::Side;
use super::{OnionHop, RendezvousAddress};
use crate::node_addresses::NodeAddress;

/// Route attempts before the anonymous path counts as failed: Moss draws
/// new relays each time.
pub(super) const ROUTE_ATTEMPTS: u8 = 2;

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
pub(super) enum Leg<T> {
    #[default]
    Idle,
    Opening,
    Ready(T),
    Failed,
}

/// What carried the last packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Carrier {
    Direct,
    Onion,
}

#[derive(Debug, Default)]
pub(super) struct Path {
    /// Bumped whenever the rendezvous or the route starts over; a job for
    /// an older one is stale.
    pub(super) local_generation: u64,
    pub(super) route_generation: u64,
    /// Either side wants it; then only the onion, or a direct path both
    /// users agreed to, carries media.
    pub(super) anonymous: bool,
    pub(super) max: bool,
    pub(super) may_ask: bool,
    pub(super) local: Leg<RendezvousAddress>,
    pub(super) remote: Option<RendezvousAddress>,
    /// The open route's relays, read once it opened.
    pub(super) route: Leg<Vec<OnionHop>>,
    /// The open route was paid with tokens and carries full video.
    pub(super) fast: bool,
    pub(super) route_attempts: u8,
    /// This side's user agreed to a direct call.
    pub(super) agreed: bool,
    /// The other side agreed and told its node, which this side learns
    /// only once its own user agreed too.
    pub(super) peer_node: Option<NodeAddress>,
    pub(super) carrier: Option<Carrier>,
    pub(super) announced: Option<Instant>,
}

impl Path {
    pub(super) fn failed(&self) -> bool {
        self.local == Leg::Failed
            || (self.route == Leg::Failed && self.route_attempts >= ROUTE_ATTEMPTS)
    }

    /// The user has to answer: the anonymous path failed, or the other
    /// side agreed to go direct and this one has not.
    pub(super) fn asks(&self) -> bool {
        self.anonymous
            && self.may_ask
            && !self.agreed
            && (self.failed() || self.peer_node.is_some())
    }

    pub(super) fn direct(&self) -> bool {
        self.agreed && self.peer_node.is_some()
    }

    /// See [`CallRoute::waits`].
    pub(super) fn waits(&self) -> bool {
        self.anonymous
            && !self.direct()
            && self.carrier.is_none()
            && (self.may_ask || !self.failed())
    }

    /// The peer's node, once both users agreed to show theirs.
    pub(super) fn agreed_node(&self) -> Option<NodeAddress> {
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

    pub(super) fn route_opened(&mut self, opened: Option<Vec<OnionHop>>, paid: bool) {
        self.fast = paid && opened.is_some();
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
    pub(super) fn yields_relay(&self) -> bool {
        match (&self.local, &self.remote) {
            (Leg::Ready(local), Some(remote)) => local.relay() == remote.relay() && local > remote,
            _ => false,
        }
    }
}
