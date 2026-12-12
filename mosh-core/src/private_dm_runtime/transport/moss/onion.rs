//! The Moss onion for calls (MOSH-179): per counterpart, the rendezvous this
//! node opened and the route to the counterpart's, which Moss names by the
//! counterpart's mailbox. Packets from that mailbox are the counterpart's.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::account_id::AccountId;
use crate::moss_ffi::{ends_share_subnet, unspent_tokens, MossFfiError, MossNode, UnspentTokens};
use crate::plus::fast_tokens::FastToken;
use crate::private_dm_runtime::transport::call_path::ROUTE_TIMEOUT;
use crate::private_dm_runtime::transport::{
    CallOnion, FastRouteError, OnionHop, RendezvousAddress, RouteRefusal,
};
use crate::shared_node::SharedMossNode;

/// Registering a mailbox waits for the relay's answer.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct OnionCall {
    local: Option<RendezvousAddress>,
    remote: Option<RendezvousAddress>,
}

pub(crate) struct MossCallOnion {
    shared_node: Arc<SharedMossNode>,
    calls: Mutex<HashMap<AccountId, OnionCall>>,
}

impl MossCallOnion {
    pub(crate) fn new(shared_node: Arc<SharedMossNode>) -> Arc<Self> {
        Arc::new(Self {
            shared_node,
            calls: Mutex::default(),
        })
    }

    fn node(&self) -> Result<Arc<MossNode>, String> {
        self.shared_node
            .current()
            .ok_or_else(|| "moss node is not running".to_string())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<AccountId, OnionCall>> {
        self.calls.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// The counterpart whose rendezvous is `mailbox`.
    pub(crate) fn account_of(&self, mailbox: &str) -> Option<AccountId> {
        self.lock()
            .iter()
            .find(|(_, call)| call.remote.as_ref().is_some_and(|r| r.mailbox() == mailbox))
            .map(|(account, _)| account.clone())
    }

    fn remote_mailbox(&self, peer: &AccountId) -> Option<String> {
        let calls = self.lock();
        Some(calls.get(peer)?.remote.as_ref()?.mailbox().to_owned())
    }

    fn local(&self, peer: &AccountId) -> Result<RendezvousAddress, String> {
        let calls = self.lock();
        let local = calls.get(peer).and_then(|call| call.local.clone());
        local.ok_or_else(|| "no rendezvous for this call".into())
    }

    /// The route to `remote` opened: packets from its mailbox are `peer`'s,
    /// and a route to an earlier mailbox of `peer` closes.
    fn routed(&self, node: &MossNode, peer: &AccountId, remote: &RendezvousAddress) {
        let replaced = self
            .lock()
            .entry(peer.clone())
            .or_default()
            .remote
            .replace(remote.clone());
        if let Some(old) = replaced.filter(|old| old.mailbox() != remote.mailbox()) {
            let _ = node.close_onion_route(old.mailbox());
        }
    }
}

impl CallOnion for MossCallOnion {
    fn open_rendezvous(
        &self,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
        fast_issuer: Option<[u8; 32]>,
    ) -> Result<RendezvousAddress, String> {
        let node = self.node()?;
        let avoid = avoid.map(RendezvousAddress::as_str);
        let opened = match fast_issuer {
            Some(issuer) => node
                .open_onion_fast_rendezvous(avoid, max, &issuer, OPEN_TIMEOUT)
                .or_else(|_| node.open_onion_rendezvous(avoid, max, OPEN_TIMEOUT)),
            None => node.open_onion_rendezvous(avoid, max, OPEN_TIMEOUT),
        }
        .map_err(|error| in_moss_words(&node, &error))?;
        let address = RendezvousAddress::try_from(opened)?;
        let replaced = self
            .lock()
            .entry(peer.clone())
            .or_default()
            .local
            .replace(address.clone());
        if let Some(old) = replaced {
            let _ = node.close_onion_rendezvous(old.as_str());
        }
        Ok(address)
    }

    fn open_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), RouteRefusal> {
        let node = self.node()?;
        let local = self.local(peer)?;
        node.open_onion_rendezvous_route(
            local.as_str(),
            remote.as_str(),
            if max { 3 } else { 2 },
            max,
            ROUTE_TIMEOUT,
        )
        .map_err(|error| refusal(&node, &error))?;
        self.routed(&node, peer, remote);
        Ok(())
    }

    fn open_fast_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        tokens: &[FastToken],
    ) -> Result<(), FastRouteError> {
        let node = self.node().map_err(|_| FastRouteError::Unpaid)?;
        let local = self.local(peer).map_err(|_| FastRouteError::Unpaid)?;
        let paid: Vec<&[u8]> = tokens.iter().map(FastToken::as_bytes).collect();
        node.open_onion_paid_route(local.as_str(), remote.as_str(), &paid, ROUTE_TIMEOUT)
            .map_err(|error| {
                let kept = match unspent_tokens(&error, node.last_error().as_deref()) {
                    UnspentTokens::All => return FastRouteError::Unpaid,
                    UnspentTokens::One(relay) => Some(relay),
                    UnspentTokens::None => None,
                };
                FastRouteError::Spent {
                    reason: error.to_string(),
                    kept,
                }
            })?;
        self.routed(&node, peer, remote);
        Ok(())
    }

    fn send(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let mailbox = self.remote_mailbox(peer).ok_or("no onion route")?;
        self.node()?
            .send_onion(&mailbox, packet)
            .map_err(|error| error.to_string())
    }

    fn route(&self, peer: &AccountId) -> Vec<OnionHop> {
        let (Some(mailbox), Ok(node)) = (self.remote_mailbox(peer), self.node()) else {
            return Vec::new();
        };
        node.onion_route_relays(&mailbox)
            .into_iter()
            .map(|relay| OnionHop {
                id: relay.id,
                operator: relay.operator,
            })
            .collect()
    }

    /// The route keeps the mailbox it was built from, so the peer still
    /// takes its packets until it routes to the next rendezvous.
    fn retire_rendezvous(&self, peer: &AccountId) {
        let local = self.lock().get_mut(peer).and_then(|call| call.local.take());
        if let (Some(local), Ok(node)) = (local, self.node()) {
            let _ = node.retire_onion_rendezvous(local.as_str());
        }
    }

    fn close(&self, peer: &AccountId) {
        let Some(call) = self.lock().remove(peer) else {
            return;
        };
        let Ok(node) = self.node() else {
            return;
        };
        if let Some(remote) = call.remote {
            let _ = node.close_onion_route(remote.mailbox());
        }
        if let Some(local) = call.local {
            let _ = node.close_onion_rendezvous(local.as_str());
        }
    }
}

/// `error` with Moss's own words for it, when it gave them.
fn in_moss_words(node: &MossNode, error: &MossFfiError) -> String {
    match node.last_error() {
        Some(said) => format!("{error}: {said}"),
        None => error.to_string(),
    }
}

/// Why Moss refused a route.
fn refusal(node: &MossNode, error: &MossFfiError) -> RouteRefusal {
    let reason = in_moss_words(node, error);
    RouteRefusal {
        shared_subnet: ends_share_subnet(&reason),
        reason,
    }
}

#[cfg(test)]
#[path = "onion_tests.rs"]
mod tests;
