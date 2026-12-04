//! Who a node serves and where the accounts it talks to are (ADR 0059).
//!
//! Moss gets no key from the host: every node is born with a fresh network
//! key of its own, while the account key comes from [`crate::account_key`]
//! and never reaches Moss. Turning an account into a node goes through the
//! node's address book, which only learns what trusted contacts and own
//! devices announce.
use super::*;
use crate::account_id::AccountId;
use crate::node_addresses::{NodeAddress, NodeAddresses};
use ed25519_dalek::SigningKey;

impl MossNode {
    /// The key this installation signs as: invitations, KeyPackages, org
    /// envelopes and channel proofs. Not the node's network key.
    pub(crate) fn account_signer(&self) -> &SigningKey {
        &self.account_signer
    }

    /// The account this node serves.
    pub fn account(&self) -> AccountId {
        AccountId::of_signer(&self.account_signer)
    }

    /// This node's network id and since when it runs, for announcing to
    /// trusted contacts and own devices. None while suspended.
    pub fn network_address(&self) -> Option<NodeAddress> {
        let since_ms = self
            .native
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .born_ms;
        Some(NodeAddress {
            node: self.network_id()?,
            since_ms,
        })
    }

    /// The installation's address book. A node the shared node births
    /// takes over the book of the one before it.
    pub fn addresses(&self) -> &Arc<NodeAddresses> {
        &self.addresses
    }

    pub(crate) fn with_addresses(mut self, addresses: Arc<NodeAddresses>) -> Self {
        self.addresses = addresses;
        self
    }

    /// The node `account` runs, if it told this installation.
    pub fn node_of(&self, account: &AccountId) -> Option<String> {
        if *account == self.account() {
            return self.network_id();
        }
        self.addresses.node_of(account)
    }

    /// The account behind a node Moss named as a sender, if it told this
    /// installation.
    pub fn account_of(&self, node: &str) -> Option<AccountId> {
        if self.network_id().as_deref() == Some(node) {
            return Some(self.account());
        }
        self.addresses.account_of(node)
    }
}
