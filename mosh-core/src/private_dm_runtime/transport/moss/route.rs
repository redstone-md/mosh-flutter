//! The one place the Moss DM transport turns an account into the node it
//! dials (ADR 0057, ADR 0059).
//!
//! A node id is a fresh network key per node, not the account. The node
//! learns where an account runs only from what trusted contacts and own
//! devices announce over MLS, and an account it was never told about is not
//! reachable through Moss at all.

use crate::account_id::AccountId;
use crate::moss_ffi::MossNode;

const NO_ADDRESS: &str = "no known node for the account";

/// The node `account` runs, as far as `node` was told.
pub(super) fn node_of(node: &MossNode, account: &AccountId) -> Result<String, String> {
    node.node_of(account).ok_or_else(|| NO_ADDRESS.to_string())
}
