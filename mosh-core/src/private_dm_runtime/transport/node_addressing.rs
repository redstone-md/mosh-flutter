//! Where nodes run (ADR 0059): this installation's, told only to trusted
//! contacts, and theirs, as they told it. Only a transport that runs a Moss
//! node keeps them; [`super::DmTransport::node_addressing`] reaches it, and
//! the methods on `dyn DmTransport` below answer for a transport without one.
use super::DmTransport;
use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;

pub trait NodeAddressing {
    /// Where this installation's node runs now, for a trusted contact to
    /// reach it directly. None when it may tell no one.
    fn local_address(&self) -> Option<NodeAddress>;

    /// Records where `account` said its node runs. Answers whether the
    /// account moved, so whoever dialled the old node asks again.
    fn learn_address(&self, account: &AccountId, address: NodeAddress) -> bool;

    /// Gives this installation's node a new network id, so a contact that
    /// knew the old one can no longer find it.
    fn rotate_address(&self);
}

/// Node addresses as a transport without a node answers: none to tell,
/// none learned and nothing to move.
impl dyn DmTransport + '_ {
    pub fn local_address(&self) -> Option<NodeAddress> {
        self.node_addressing()?.local_address()
    }

    pub fn learn_address(&self, account: &AccountId, address: NodeAddress) -> bool {
        self.node_addressing()
            .is_some_and(|addresses| addresses.learn_address(account, address))
    }

    pub fn rotate_address(&self) {
        if let Some(addresses) = self.node_addressing() {
            addresses.rotate_address();
        }
    }
}
