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
//! own user did.

mod jobs;
pub(super) mod paths;

use flutter_rust_bridge::frb;
use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
pub use paths::CallPaths;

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
}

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
    /// relay, nor with `max` at a relay of its operator.
    fn open_rendezvous(
        &self,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
    ) -> Result<RendezvousAddress, String>;

    /// Builds and confirms the route from the call's rendezvous to `peer`'s
    /// at `remote`: two relays, or with `max` three of distinct operators.
    /// From now on packets from `remote`'s mailbox are `peer`'s.
    fn open_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), String>;

    /// Sends one packet over the open route to `peer`.
    fn send(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String>;

    /// The relays of the open route to `peer`, in order; none when closed.
    fn route(&self, peer: &AccountId) -> Vec<OnionHop>;

    /// Forgets the call's route and rendezvous.
    fn close(&self, peer: &AccountId);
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

/// One relay of the route a call's media takes: the operator its advert
/// declares (empty for none) and the start of its node id.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CallRelay {
    pub operator_name: String,
    pub short_id: String,
}

impl From<OnionHop> for CallRelay {
    fn from(hop: OnionHop) -> Self {
        Self {
            short_id: hop.id.chars().take(8).collect(),
            operator_name: hop.operator,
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
    /// The call must not show either side's IP until both users agreed.
    pub anonymous: bool,
}

impl CallRoute {
    /// An anonymous call still building its path, or waiting for its user
    /// to answer: no connection yet, and none expected until then.
    pub fn waits(&self) -> bool {
        self.anonymous && (self.kind == CallRouteKind::Connecting || self.ask_direct)
    }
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
