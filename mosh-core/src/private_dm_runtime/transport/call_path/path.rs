//! One call's path: its rendezvous, the route to the other side's, and
//! whether both users agreed to go direct. `paths.rs` drives it.

use std::sync::Arc;
use std::time::Instant;

use super::fast::{Gift, TokenAsk};
use super::jobs::Side;
use super::tries::Tries;
use super::watch::Watch;
use super::{OnionHop, RendezvousAddress, RouteRefusal};
use crate::node_addresses::NodeAddress;
use crate::plus::fast_tokens::FastToken;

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

/// The open route: its relays and the rendezvous it starts at, whose
/// mailbox its packets carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Route {
    pub(super) hops: Vec<OnionHop>,
    pub(super) from: RendezvousAddress,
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
    pub(super) route: Leg<Route>,
    /// The other side's rendezvous the last route opened to.
    pub(super) routed_to: Option<RendezvousAddress>,
    /// What arrives from the other side (`watch.rs`).
    pub(super) watch: Watch,
    /// This side renewed its rendezvous since the other side's packets last
    /// arrived for a while without a gap.
    pub(super) renewed: bool,
    /// Moss refused the route as its two end relays share a subnet.
    pub(super) clashed: bool,
    /// The open route was paid with tokens and carries full video.
    pub(super) fast: bool,
    pub(super) local_tries: Tries,
    pub(super) route_tries: Tries,
    /// This side's user agreed to a direct call.
    pub(super) agreed: bool,
    /// This side's user took that agreement back, which is told until the
    /// call ends or the user agrees again.
    pub(super) withdrawn: bool,
    /// The other side agreed and told its node, which this side learns
    /// only once its own user agreed too.
    pub(super) peer_node: Option<NodeAddress>,
    /// The other side took its agreement back and is told this side's
    /// node no more, until it agrees again.
    pub(super) peer_withdrawn: bool,
    pub(super) carrier: Option<Carrier>,
    pub(super) announced: Option<Instant>,
    /// The other side holds no tokens for its leg and is due this side's
    /// gift, if it can spare one (MOSH-180).
    pub(super) asked: bool,
    /// The tokens this side gave for the other side's leg: one gift a
    /// call, told again whenever asked.
    pub(super) given: Option<Vec<FastToken>>,
    /// The tokens the other side gave for this side's leg.
    pub(super) gifted: Option<Arc<Gift>>,
    /// This side's asks for the other side's tokens: a few per
    /// rendezvous, not one with every repeat.
    pub(super) token_ask: Option<TokenAsk>,
}

impl Path {
    /// Moss refused a leg for the whole window, nothing can open it, or
    /// nothing arrives even at a renewed rendezvous.
    pub(super) fn failed(&self) -> bool {
        self.local_tries.gave_up() || self.route_tries.gave_up() || self.silent_after_renewal()
    }

    /// Whether to open this side's rendezvous now.
    pub(super) fn opens_local(&self, now: Instant) -> bool {
        self.local_tries.opens(&self.local, now)
    }

    /// Whether to open the route now.
    pub(super) fn opens_route(&self, now: Instant) -> bool {
        self.route_tries.opens(&self.route, now)
    }

    /// The onion carries the call: it is anonymous and not direct.
    pub(super) fn over_onion(&self) -> bool {
        self.anonymous && !self.direct()
    }

    /// No onion runs on this side: the rendezvous fails for good.
    pub(super) fn without_onion(&mut self) {
        self.local = Leg::Failed;
        self.local_tries.give_up();
    }

    /// Sending over the open route failed at `now`: it opens again at once.
    pub(super) fn route_broke(&mut self, now: Instant) {
        self.route = Leg::Failed;
        self.fast = false;
        self.route_tries.broke(now);
        self.route_generation += 1;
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
        self.over_onion()
            && (self.carrier.is_none() || !self.watch.heard())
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

    /// Opens this side's rendezvous again, and with it the route.
    pub(super) fn restart_local(&mut self) {
        self.local = Leg::Idle;
        self.local_tries = Tries::default();
        (self.watch, self.renewed) = (Watch::default(), false);
        self.local_generation += 1;
        self.restart_route();
    }

    /// Opens the route again from the start.
    pub(super) fn restart_route(&mut self) {
        self.route = Leg::Idle;
        self.fast = false;
        self.route_tries = Tries::default();
        self.route_generation += 1;
        self.announced = None;
        self.carrier = None;
        self.clashed = false;
    }

    /// What came of opening this side's rendezvous at `now`; it is told
    /// anew. A renewed one leaves the route where it is (`watch.rs`).
    pub(super) fn rendezvous_opened(&mut self, opened: Option<RendezvousAddress>, now: Instant) {
        match opened {
            Some(address) => {
                (self.local, self.local_tries) = (Leg::Ready(address), Tries::default());
                self.clashed = false;
            }
            None => {
                self.local = Leg::Failed;
                self.local_tries.refused(now);
            }
        }
        self.announced = None;
    }

    /// What came of opening the route at `now`. One that turned to the
    /// other side's new rendezvous hears it only once that side's route
    /// moves too, as the other side's packets came from the mailbox this
    /// node routes to no more (`watch.rs`).
    pub(super) fn route_opened(
        &mut self,
        opened: Result<Vec<OnionHop>, RouteRefusal>,
        paid: bool,
        now: Instant,
    ) {
        self.fast = paid && opened.is_ok();
        self.clashed = opened.as_ref().is_err_and(|refusal| refusal.shared_subnet);
        match (opened, self.local.clone()) {
            (Ok(hops), Leg::Ready(from)) => {
                let route = Route { hops, from };
                (self.route, self.route_tries) = (Leg::Ready(route), Tries::default());
                let turned = self.routed_to.is_some() && self.routed_to != self.remote;
                if turned {
                    self.watch.expect(now);
                }
                self.routed_to.clone_from(&self.remote);
            }
            _ => {
                self.route = Leg::Failed;
                self.route_tries.refused(now);
            }
        }
    }

    /// This side's user took back the direct call it agreed to.
    pub(super) fn withdraw(&mut self) {
        if self.agreed {
            (self.agreed, self.withdrawn) = (false, true);
            self.back_to_onion();
        }
    }

    /// The other side took back its agreement: its node carries no media,
    /// and it learns no node of this side's.
    pub(super) fn peer_withdrew(&mut self) {
        self.peer_withdrawn = true;
        if self.peer_node.take().is_some() {
            self.back_to_onion();
        }
    }

    /// The direct call is off: media goes over the onion again, which is
    /// built anew when it had failed, as it usually had before a direct
    /// call, with its rebuilds to spend again.
    fn back_to_onion(&mut self) {
        self.announced = None;
        self.watch = Watch::default();
        if self.failed() {
            self.restart_local();
        }
    }

    /// Both sides chose one relay, which would then see both, or relays
    /// Moss will not put at the two ends of one route: the side with the
    /// greater address moves.
    pub(super) fn yields_relay(&self) -> bool {
        match (&self.local, &self.remote) {
            (Leg::Ready(local), Some(remote)) => {
                (self.clashed || local.relay() == remote.relay()) && local > remote
            }
            _ => false,
        }
    }

    /// This side moves its rendezvous for [`Self::yields_relay`].
    pub(super) fn yield_relay(&mut self) {
        (self.local, self.clashed) = (Leg::Idle, false);
        self.local_generation += 1;
    }
}
