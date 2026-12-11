//! How a call's media reaches someone who must not learn this installation's
//! address (MOSH-179, ADR 0044).
//!
//! Such a call meets at rendezvous on the Moss onion: each side registers a
//! mailbox at a relay it keeps a session with and tells the other side its
//! address through the call's signalling, which already goes over Tor. Each
//! side then routes its media through its own relay to the other's. No
//! address names a node, so neither side can find the other's IP with what
//! it learned. A call is anonymous when either side wants it; it goes direct
//! only once both users agreed, each side telling its node only after its
//! own user did, and goes back to the onion on both sides once either takes
//! that back.

mod fast;
mod jobs;
mod path;
pub(super) mod paths;
pub(crate) mod tries;
pub(crate) mod watch;

use std::time::Duration;

use flutter_rust_bridge::frb;
use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
use crate::plus::fast_tokens::FastToken;
pub use paths::CallPaths;

/// Why a packet larger than the anonymous route carries was refused; the
/// call's sender counts these apart from other refusals.
pub(crate) const TOO_LARGE_FOR_ONION: &str = "the packet is too large for the onion";

/// One side of a rendezvous as Moss names it: `<mailbox>.<relay>.<key>` in
/// hex. The mailbox is also the sender id the other side's packets arrive
/// under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RendezvousAddress(String);

impl RendezvousAddress {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn mailbox(&self) -> &str {
        self.part(0)
    }

    /// The relay the mailbox waits at.
    pub fn relay(&self) -> &str {
        self.part(1)
    }

    fn part(&self, index: usize) -> &str {
        self.0.split('.').nth(index).unwrap_or_default()
    }
}

impl TryFrom<String> for RendezvousAddress {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let hex_part =
            |part: &str| !part.is_empty() && part.len() <= 66 && hex::decode(part).is_ok();
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() == 3 && parts.iter().all(|part| hex_part(part)) {
            Ok(Self(text))
        } else {
            Err("not a rendezvous address".into())
        }
    }
}

impl From<RendezvousAddress> for String {
    fn from(address: RendezvousAddress) -> Self {
        address.0
    }
}

/// What one side of a call tells the other about its media path, inside
/// the call's authenticated signalling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathSignal {
    /// Send my media to this rendezvous.
    Onion(RendezvousAddress),
    /// My user agreed to a direct call, and my node runs here.
    Direct(NodeAddress),
    /// I hold no Mosh+ tokens to pay my leg of the call (MOSH-180).
    NeedTokens,
    /// Mosh+ tokens for your leg of this call, one per relay.
    Gift(Vec<FastToken>),
    /// My user took back the direct call: send my media to my rendezvous
    /// again, never to the node I told (MOSH-185).
    Withdraw,
}

impl PathSignal {
    /// Whether the signal is of a size a call carries.
    pub fn bounded(&self) -> bool {
        match self {
            Self::Onion(_) | Self::NeedTokens | Self::Withdraw => true,
            Self::Direct(node) => node.node.len() <= 128,
            Self::Gift(tokens) => tokens.len() == fast::FAST_RELAYS,
        }
    }
}

/// How long opening a route waits for a probe to cross it.
pub(crate) const ROUTE_TIMEOUT: Duration = Duration::from_secs(15);

/// One relay of an onion route and who runs it, as its advert declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnionHop {
    pub id: String,
    pub operator: String,
}

/// The Moss onion as calls use it. Implemented by the transports that run
/// a node (Moss, the test net); every call blocks, so it runs off any lock.
pub trait CallOnion: Send + Sync {
    /// Registers a rendezvous for the call with `peer`, never at `avoid`'s
    /// relay, nor with `max` at a relay of its operator. With `fast_issuer`,
    /// the key id of tokens this device holds, it waits at a relay that
    /// redeems them when one is known; without, fast relays count for
    /// nothing.
    fn open_rendezvous(
        &self,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
        fast_issuer: Option<[u8; 32]>,
    ) -> Result<RendezvousAddress, String>;

    /// Builds and confirms the route from the call's rendezvous to `peer`'s
    /// at `remote`: two relays, or with `max` three of distinct operators.
    /// From now on packets from `remote`'s mailbox are `peer`'s.
    fn open_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), RouteRefusal>;

    /// `open_route` with two relays that redeem `tokens`, paying each relay
    /// one in order; such a route carries full video (MOSH-180).
    fn open_fast_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        tokens: &[FastToken],
    ) -> Result<(), FastRouteError>;

    /// Sends one packet over the open route to `peer`.
    fn send(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String>;

    /// The relays of the open route to `peer`, in order; none when closed.
    fn route(&self, peer: &AccountId) -> Vec<OnionHop>;

    /// Forgets the call's rendezvous, as nothing from `peer` arrived there
    /// (MOSH-191): its relay is this node's guard no more and goes last in
    /// its rendezvous picks for a while. The route stays open until one
    /// opens anew.
    fn retire_rendezvous(&self, peer: &AccountId);

    /// Forgets the call's route and rendezvous.
    fn close(&self, peer: &AccountId);
}

/// Why Moss would not open a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRefusal {
    pub reason: String,
    /// The route's two end relays share a subnet, which Moss refuses as it
    /// refuses one relay at both ends.
    pub shared_subnet: bool,
}

impl From<String> for RouteRefusal {
    fn from(reason: String) -> Self {
        Self {
            reason,
            shared_subnet: false,
        }
    }
}

impl From<&str> for RouteRefusal {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}

/// Why a route paid with tokens did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastRouteError {
    /// No route through relays that redeem the tokens: none left this
    /// device.
    Unpaid,
    /// The route broke once the tokens were sent. They count as spent, but
    /// for the token at `kept`: its relay refused the route before taking
    /// it, as one over its bandwidth limit does.
    Spent { reason: String, kept: Option<usize> },
}

impl FastRouteError {
    /// A route that broke after every relay could take its token.
    pub fn spent(reason: impl Into<String>) -> Self {
        Self::Spent {
            reason: reason.into(),
            kept: None,
        }
    }
}

/// The fast-relay tokens a call path pays with (MOSH-180).
pub trait FastTokens: Send + Sync {
    /// The issuer key id of the tokens held, when at least `count` are.
    fn issuer(&self, count: usize) -> Option<[u8; 32]>;
    /// Takes `count` tokens, gone from the store before they are returned.
    fn take(&self, count: usize) -> Option<Vec<FastToken>>;
    /// Puts back tokens that never left this device.
    fn restore(&self, tokens: &[FastToken]);
}

/// What carries a call's media right now, as the header names it.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum CallRouteKind {
    /// Nothing carries media yet.
    #[default]
    Connecting,
    /// Straight to the other side's node, which sees this IP.
    Direct,
    /// Through Moss's own relay, end to end encrypted.
    Relayed,
    /// Through Moss onion relays; neither side sees the other's IP.
    Onion,
    /// The anonymous path could not be built or broke.
    Failed,
}

/// The operator a relay Mosh runs declares (`onion_relay.operator` in its
/// Moss config, mosh-wake/README.md): `mosh/<host>`, so each host counts as
/// an operator of its own for maximum calls (MOSH-193), or plain `mosh` on
/// relays configured before that.
pub const MOSH_OPERATOR: &str = "mosh";

/// Whether `operator` is one Mosh's relays declare; `moshi` is not.
fn is_mosh_operator(operator: &str) -> bool {
    operator
        .strip_prefix(MOSH_OPERATOR)
        .is_some_and(|host| host.is_empty() || host.starts_with('/'))
}

/// Who runs a relay, as far as the operator its advert declares tells. The
/// tag is self-declared, so no other name it chose is shown.
#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum RelayOperator {
    /// The relay declares Mosh as its operator.
    Mosh,
    /// A member of the network runs it.
    #[default]
    Member,
}

/// One relay of the route a call's media takes: the operator its advert
/// declares (empty for none), who that makes run it, and the start of its
/// node id.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CallRelay {
    pub operator_name: String,
    pub operator_class: RelayOperator,
    pub short_id: String,
}

impl From<OnionHop> for CallRelay {
    fn from(hop: OnionHop) -> Self {
        let operator_class = if is_mosh_operator(&hop.operator) {
            RelayOperator::Mosh
        } else {
            RelayOperator::Member
        };
        Self {
            short_id: hop.id.chars().take(8).collect(),
            operator_name: hop.operator,
            operator_class,
        }
    }
}

/// The path a call's media takes, read from what carried its last packet.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CallRoute {
    pub kind: CallRouteKind,
    /// The onion relays in order, when `kind` is onion.
    pub relays: Vec<CallRelay>,
    /// The user has to say whether to call directly, which shows the other
    /// side this IP: the anonymous path failed, or the other side asked.
    pub ask_direct: bool,
    /// An anonymous call with nothing carrying it yet that still expects
    /// a path: its route is opening, or its users may still agree to go
    /// direct. No connection is expected meanwhile.
    pub waits: bool,
    /// This side's media goes through relays that each took one of its
    /// Mosh+ tokens, at full video quality rather than the onion's cap.
    pub fast: bool,
}

/// A transport that decides call paths: what the native call drives.
pub trait CallPathControl: Send + Sync {
    /// Advances the call with `peer` and returns what to tell it.
    fn step_call(&self, peer: &AccountId) -> Vec<PathSignal>;
    /// Takes what `peer` told about its path.
    fn receive_call(&self, peer: &AccountId, signal: PathSignal);
    /// The user agreed to call `peer` directly.
    fn call_directly(&self, peer: &AccountId);
    /// The call with `peer` is over.
    fn end_call(&self, peer: &AccountId);
    fn call_route(&self, peer: &AccountId) -> CallRoute;
}
