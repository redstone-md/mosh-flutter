//! The Moss onion of the test net (MOSH-179): relays that declare an
//! operator, mailboxes registered at them, and routes from one endpoint's
//! mailbox to another's. A packet arrives tagged with the sender's mailbox,
//! never its node, the way Moss delivers a rendezvous exit. Fast relays
//! redeem one issuer's tokens, each once, as Moss's do (MOSH-180).
use super::*;
use crate::plus::fast_tokens::{FastToken, KEY_ID};
use crate::private_dm_runtime::transport::{
    CallOnion, FastRouteError, OnionHop, RendezvousAddress, RouteRefusal,
};
use std::collections::HashSet;
use std::time::Duration;

/// A relay that redeems tokens of one issuer and the tokens it took; a
/// `full` one is over its bandwidth limit.
struct FastRelay {
    issuer: [u8; 32],
    spent: HashSet<Vec<u8>>,
    full: bool,
}

#[derive(Default)]
struct OnionCall {
    local: Option<RendezvousAddress>,
    remote: Option<RendezvousAddress>,
    route: Vec<OnionHop>,
    /// The mailbox the route was built from, which its packets carry.
    signer: String,
}

#[derive(Default)]
pub(super) struct OnionNet {
    relays: Vec<OnionHop>,
    /// The fast ones among them, by id.
    fast: HashMap<String, FastRelay>,
    /// Which account registered each mailbox.
    mailboxes: HashMap<String, String>,
    /// By the account that opened them and the counterpart.
    calls: HashMap<(String, String), OnionCall>,
    /// Every relay refuses, the way Moss answers with no consenting relay.
    broken: bool,
    /// Relays that take routes and then drop every packet they carry.
    silent: HashSet<String>,
    /// Relays that carry packets on but drop what they hand down to the
    /// mailboxes waiting at them.
    deaf: HashSet<String>,
    /// The relays each account retired a rendezvous at, which it picks
    /// last.
    retired: HashSet<(String, String)>,
    /// The subnet of each relay placed in one; the others share none.
    subnets: HashMap<String, usize>,
    /// How long a route takes to confirm.
    confirm_in: Duration,
    /// The accounts whose next route loses its probe.
    lose_probe: HashSet<String>,
    /// Moves the net's time on while a route confirms.
    pass: Option<Arc<dyn Fn(Duration) + Send + Sync>>,
    issued: u64,
    sent: HashMap<String, usize>,
}

impl OnionNet {
    fn operator(&self, relay: &str) -> Option<&str> {
        self.relays
            .iter()
            .find(|hop| hop.id == relay)
            .map(|hop| hop.operator.as_str())
    }

    fn relay(&self, id: &str) -> Option<OnionHop> {
        self.relays.iter().find(|hop| hop.id == id).cloned()
    }

    /// Whether relays `a` and `b` share a subnet.
    fn share_subnet(&self, a: &str, b: &str) -> bool {
        self.subnets
            .get(a)
            .is_some_and(|subnet| self.subnets.get(b) == Some(subnet))
    }

    fn issue(&mut self) -> String {
        self.issued += 1;
        format!("{:064x}", self.issued)
    }

    /// The counterpart whose mailbox `sender` is, as `at` opened its call.
    pub(super) fn sender(&self, at: &str, sender: &str) -> Option<String> {
        self.calls
            .iter()
            .find(|((owner, _), call)| {
                owner == at && call.remote.as_ref().is_some_and(|r| r.mailbox() == sender)
            })
            .map(|((_, peer), _)| peer.clone())
    }

    fn open_rendezvous(
        &mut self,
        owner: &str,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
        fast_issuer: Option<[u8; 32]>,
    ) -> Result<RendezvousAddress, String> {
        let avoided = avoid.map(RendezvousAddress::relay);
        let avoided_operator = avoided.and_then(|relay| self.operator(relay));
        let mut candidates: Vec<&OnionHop> = self
            .relays
            .iter()
            .filter(|hop| !self.broken && Some(hop.id.as_str()) != avoided)
            .filter(|hop| !avoided.is_some_and(|relay| self.share_subnet(&hop.id, relay)))
            .filter(|hop| !max || Some(hop.operator.as_str()) != avoided_operator)
            .collect();
        // As Moss orders them: fast relays first, retired ones last.
        candidates.sort_by_key(|hop| {
            let retired = self.retired.contains(&(owner.to_owned(), hop.id.clone()));
            let redeems = fast_issuer.is_some_and(|issuer| self.redeems(&hop.id, &issuer));
            (retired, !redeems)
        });
        let relay = candidates
            .first()
            .map(|hop| hop.id.clone())
            .ok_or("no consenting relay")?;
        let mailbox = self.issue();
        let address = RendezvousAddress::try_from(format!("{mailbox}.{relay}.02"))?;
        self.mailboxes.insert(mailbox, owner.to_owned());
        let call = self
            .calls
            .entry((owner.to_owned(), peer.as_str().to_owned()))
            .or_default();
        if let Some(old) = call.local.replace(address.clone()) {
            self.mailboxes.remove(old.mailbox());
        }
        Ok(address)
    }

    /// Hands `packet` to the owner of the counterpart's mailbox, tagged with
    /// the mailbox the route was built from; none when the packet is
    /// dropped on the way, which the sender never learns: a silent relay
    /// carries it, the last one is deaf, or the mailbox is gone.
    fn send(&mut self, owner: &str, peer: &AccountId) -> Result<Option<(String, String)>, String> {
        let call = self
            .calls
            .get(&(owner.to_owned(), peer.as_str().to_owned()))
            .filter(|call| !call.route.is_empty() && !self.broken)
            .ok_or("no onion route")?;
        let remote = call.remote.as_ref().ok_or("no route")?;
        *self.sent.entry(owner.to_owned()).or_default() += 1;
        let silent = call.route.iter().any(|hop| self.silent.contains(&hop.id));
        let deaf = self.deaf.contains(remote.relay());
        let to = self.mailboxes.get(remote.mailbox()).cloned();
        Ok(to
            .filter(|_| !silent && !deaf)
            .map(|to| (to, call.signer.clone())))
    }

    /// `owner` runs a new node: the mailboxes and routes its old one held
    /// are gone, as Moss's are with the node that registered them.
    pub(super) fn node_moved(&mut self, owner: &str) {
        self.calls.retain(|(account, _), _| account != owner);
        self.mailboxes.retain(|_, account| account != owner);
    }

    /// Closes the call's rendezvous, keeping its route, and puts its relay
    /// last in `owner`'s picks for the rest of the test, as Moss does for a
    /// while.
    fn retire(&mut self, owner: &str, peer: &AccountId) {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        let local = self.calls.get_mut(&key).and_then(|call| call.local.take());
        if let Some(local) = local {
            self.mailboxes.remove(local.mailbox());
            self.retired
                .insert((owner.to_owned(), local.relay().to_owned()));
        }
    }

    fn close(&mut self, owner: &str, peer: &AccountId) {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        if let Some(local) = self.calls.remove(&key).and_then(|call| call.local) {
            self.mailboxes.remove(local.mailbox());
        }
    }
}

/// One endpoint's side of the onion.
pub(super) struct MemoryCallOnion {
    pub(super) net: Arc<MemoryNet>,
    pub(super) account: String,
}

impl CallOnion for MemoryCallOnion {
    fn open_rendezvous(
        &self,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
        fast_issuer: Option<[u8; 32]>,
    ) -> Result<RendezvousAddress, String> {
        let mut state = self.net.lock();
        let onion = &mut state.onion;
        onion.open_rendezvous(&self.account, peer, avoid, max, fast_issuer)
    }

    fn open_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), RouteRefusal> {
        let mut state = self.net.lock();
        state.onion.open_route(&self.account, peer, remote, max)
    }

    fn open_fast_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        tokens: &[FastToken],
    ) -> Result<(), FastRouteError> {
        let mut state = self.net.lock();
        state
            .onion
            .open_fast_route(&self.account, peer, remote, tokens)
    }

    fn send(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let mut state = self.net.lock();
        let Some((to, sender)) = state.onion.send(&self.account, peer)? else {
            return Ok(());
        };
        let endpoint = state.endpoints.get_mut(&to).ok_or("peer missing")?;
        endpoint.packet_inbox.push(MossReceivedMessage {
            channel: format!("{}{sender}", crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX),
            payload: packet.to_vec(),
        });
        Ok(())
    }

    fn route(&self, peer: &AccountId) -> Vec<OnionHop> {
        let state = self.net.lock();
        let key = (self.account.clone(), peer.as_str().to_owned());
        state
            .onion
            .calls
            .get(&key)
            .map(|call| call.route.clone())
            .unwrap_or_default()
    }

    fn retire_rendezvous(&self, peer: &AccountId) {
        self.net.lock().onion.retire(&self.account, peer);
    }

    fn close(&self, peer: &AccountId) {
        self.net.lock().onion.close(&self.account, peer);
    }
}

#[path = "onion_knobs.rs"]
mod knobs;
#[path = "onion_route.rs"]
mod route;
