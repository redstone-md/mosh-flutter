//! Where accounts run their Moss node right now, as far as this installation
//! was told (ADR 0059).
//!
//! A node id is a fresh network key per node, so nothing in the network maps
//! an account to it. Trusted contacts and own devices tell each other their
//! current node in an encrypted frame, and this book keeps the latest one per
//! account. Everything that dials a node by account asks here; an account the
//! book does not know is unreachable directly, never dialled by its id.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;

/// One node an account runs, and since when, on the sender's clock. A later
/// node of the same account replaces an earlier one; a frame that arrives
/// late cannot move the account back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeAddress {
    pub node: String,
    pub since_ms: u64,
}

#[derive(Debug, Default)]
pub struct NodeAddresses {
    known: Mutex<HashMap<AccountId, NodeAddress>>,
}

impl NodeAddresses {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<AccountId, NodeAddress>> {
        self.known.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Records `address` for `account` unless the book already has a later
    /// one. Answers whether the account moved.
    pub fn learn(&self, account: &AccountId, address: NodeAddress) -> bool {
        let mut known = self.lock();
        match known.get(account) {
            Some(current) if current.since_ms > address.since_ms || *current == address => false,
            _ => {
                known.insert(account.clone(), address);
                true
            }
        }
    }

    /// The node `account` was last said to run.
    pub fn node_of(&self, account: &AccountId) -> Option<String> {
        self.lock().get(account).map(|address| address.node.clone())
    }

    /// The account that said it runs `node`.
    pub fn account_of(&self, node: &str) -> Option<AccountId> {
        self.lock()
            .iter()
            .find(|(_, address)| address.node == node)
            .map(|(account, _)| account.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(node: &str, since_ms: u64) -> NodeAddress {
        NodeAddress {
            node: node.to_string(),
            since_ms,
        }
    }

    #[test]
    fn a_later_node_replaces_an_earlier_one_and_a_late_frame_cannot_undo_it() {
        let book = NodeAddresses::default();
        let alice = AccountId::new("alice");
        assert!(book.learn(&alice, at("first", 10)));
        assert!(book.learn(&alice, at("second", 20)));
        assert!(!book.learn(&alice, at("first", 10)));
        assert!(!book.learn(&alice, at("second", 20)));
        assert_eq!(book.node_of(&alice).as_deref(), Some("second"));
        assert_eq!(book.account_of("second"), Some(alice));
        assert_eq!(book.account_of("first"), None);
    }

    #[test]
    fn an_account_nobody_announced_has_no_node() {
        let book = NodeAddresses::default();
        assert_eq!(book.node_of(&AccountId::new("stranger")), None);
    }
}
