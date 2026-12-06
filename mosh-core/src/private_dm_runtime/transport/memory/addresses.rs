//! Moss after MOSH-178 in memory: nobody finds a node by account (ADR 0059).
//!
//! On a net with private addresses an endpoint dials a peer's node only
//! after its sessions were told that node, and only while the peer still
//! runs it; a room frame reaches only endpoints that opened the room. An
//! endpoint can move to a new node, the way a restarted or rotated Moss node
//! does, and whoever knew the old one loses it, as the call rendezvous and
//! routes the old node held are lost.

use super::*;
use crate::node_addresses::NodeAddress;

impl NetState {
    /// The node `from` dials for `to`, if any.
    pub(super) fn dial_node(&self, from: &str, to: &AccountId) -> Option<String> {
        let current = self.node_of(to.as_str())?;
        if !self.private_addresses {
            return Some(current.to_owned());
        }
        let told = self.endpoints.get(from)?.learned.get(to.as_str())?;
        (told.node == current).then(|| current.to_owned())
    }

    /// Whether `to` hears a frame published in `room`.
    pub(super) fn hears_room(&self, to: &str, room: &str) -> bool {
        !self.private_addresses
            || self
                .endpoints
                .get(to)
                .is_some_and(|endpoint| endpoint.open_rooms.contains(room))
    }

    /// The account `at` knows behind the sender node Moss would report.
    pub(super) fn sender_account(&self, at: &str, node: &str) -> Option<String> {
        if !self.private_addresses {
            return self.account_of(node).map(str::to_owned);
        }
        self.endpoints
            .get(at)?
            .learned
            .iter()
            .find(|(_, address)| address.node == node)
            .map(|(account, _)| account.clone())
    }

    pub(super) fn local_address(&self, account: &str) -> Option<NodeAddress> {
        let endpoint = self.endpoints.get(account)?;
        Some(NodeAddress {
            node: endpoint.node.clone(),
            since_ms: endpoint.since_ms,
        })
    }

    pub(super) fn learn(&mut self, at: &str, account: &AccountId, address: NodeAddress) -> bool {
        let Some(endpoint) = self.endpoints.get_mut(at) else {
            return false;
        };
        let known = endpoint.learned.get(account.as_str());
        if known.is_some_and(|known| known.since_ms > address.since_ms || *known == address) {
            return false;
        }
        endpoint.learned.insert(account.to_string(), address);
        true
    }

    /// Puts `account` on a node it never ran before; its links follow.
    pub(super) fn move_to_new_node(&mut self, account: &str) {
        self.moves += 1;
        let fresh = format!("node-{account}-{}", self.moves);
        let Some(endpoint) = self.endpoints.get_mut(account) else {
            return;
        };
        let old = std::mem::replace(&mut endpoint.node, fresh.clone());
        endpoint.since_ms += 1;
        self.onion.node_moved(account);
        let rename = |node: String| if node == old { fresh.clone() } else { node };
        self.links = std::mem::take(&mut self.links)
            .into_iter()
            .map(|((from, to), link)| ((rename(from), rename(to)), link))
            .collect();
    }
}

impl MemoryNet {
    /// A net where nobody's node is found by account: see the module docs.
    pub fn private_addresses() -> Arc<Self> {
        let net = Self::default();
        net.lock().private_addresses = true;
        Arc::new(net)
    }

    /// Moves `account` to a node of its own it never ran before, the way a
    /// network change or a rotation does.
    pub fn move_to_new_node(&self, account: &str) {
        self.lock().move_to_new_node(account);
    }

    /// Restarts `account`'s process: a new node that knows no other node.
    pub fn restart(&self, account: &str) {
        let mut state = self.lock();
        state.move_to_new_node(account);
        if let Some(endpoint) = state.endpoints.get_mut(account) {
            endpoint.learned.clear();
        }
    }

    /// Tells `at` the node `of` runs now, the way a shared channel or
    /// group would.
    pub fn introduce(&self, at: &str, of: &str) {
        let mut state = self.lock();
        if let Some(address) = state.local_address(of) {
            state.learn(at, &AccountId::new(of), address);
        }
    }

    /// The rooms `account` has open on this net now.
    pub fn open_rooms(&self, account: &str) -> usize {
        let state = self.lock();
        state
            .endpoints
            .get(account)
            .map_or(0, |endpoint| endpoint.open_rooms.len())
    }

    /// The node `from`'s sessions were told `of` runs.
    pub fn learned_node(&self, from: &str, of: &str) -> Option<String> {
        let state = self.lock();
        Some(state.endpoints.get(from)?.learned.get(of)?.node.clone())
    }
}
