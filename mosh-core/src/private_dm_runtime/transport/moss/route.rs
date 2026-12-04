//! The one place the Moss DM transport turns an account into the node it
//! dials, and a node Moss names as a sender back into an account (ADR 0057).
//!
//! An account's key is still its Moss node key, so both directions are the
//! identity today. MOSH-178 gives the node a rotating key of its own and
//! replaces these two lookups with the addresses accounts send each other over
//! MLS. Nothing outside this module may assume the two ids are equal.

use crate::account_id::AccountId;

/// The Moss node id `account` is reached at.
pub(crate) fn node_of(account: &AccountId) -> &str {
    account.as_str()
}

/// The account behind a node id Moss reported.
pub(crate) fn account_of(node: &str) -> AccountId {
    AccountId::new(node)
}
