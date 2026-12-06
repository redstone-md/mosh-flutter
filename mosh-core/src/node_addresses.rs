//! Where accounts run their Moss node right now, as far as this installation
//! was told (ADR 0059).
//!
//! A node id is a fresh network key per node, so nothing in the network maps
//! an account to it. A trusted contact is told the current node in an MLS
//! frame; members of a room the node joined, own devices among them, read
//! it from a [`SignedAddress`] published there. The process keeps one book
//! with the latest node per account, outliving every node it runs.
//! Everything that dials a node by account asks here; an account the book
//! does not know is unreachable directly, never dialled by its id.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;

/// The room channel a node announces itself on, in every room it joined.
pub const ADDRESS_CHANNEL: &str = "mosh-node-address";
const CONTEXT: &[u8] = b"mosh-node-address-v1\0";

// The book and ANSWER_DUE stay out of api/shared_runtime: moss_ffi, below
// the api layer, reads and feeds them for every node of the process.
/// The book of this process.
pub fn book() -> &'static NodeAddresses {
    static BOOK: OnceLock<NodeAddresses> = OnceLock::new();
    BOOK.get_or_init(NodeAddresses::default)
}

/// Set when a room member moved or appeared, so this node answers with
/// its own address instead of waiting for the next refresh.
static ANSWER_DUE: AtomicBool = AtomicBool::new(false);

/// Whether a room member moved since the last call.
pub(crate) fn take_answer_due() -> bool {
    ANSWER_DUE.swap(false, Ordering::AcqRel)
}

/// An account's node as its account key signed it. Moss names the node
/// that published a room frame, so a claim counts only from that node.
#[derive(Serialize, Deserialize)]
pub struct SignedAddress {
    account: AccountId,
    address: NodeAddress,
    signature: String,
}

impl SignedAddress {
    pub fn sign(signer: &SigningKey, address: NodeAddress) -> Self {
        let account = AccountId::of_signer(signer);
        let signature = signer.sign(&signing_input(&account, &address));
        Self {
            account,
            address,
            signature: hex::encode(signature.to_bytes()),
        }
    }

    /// The claim, if its account signed it and `publisher` is its node.
    pub fn verify(self, publisher: &str) -> Option<(AccountId, NodeAddress)> {
        if self.address.node != publisher {
            return None;
        }
        let key: [u8; 32] = hex::decode(self.account.as_str()).ok()?.try_into().ok()?;
        let signature: [u8; 64] = hex::decode(&self.signature).ok()?.try_into().ok()?;
        VerifyingKey::from_bytes(&key)
            .ok()?
            .verify(
                &signing_input(&self.account, &self.address),
                &Signature::from_bytes(&signature),
            )
            .ok()?;
        Some((self.account, self.address))
    }
}

fn signing_input(account: &AccountId, address: &NodeAddress) -> Vec<u8> {
    let mut input = CONTEXT.to_vec();
    for part in [account.as_str(), address.node.as_str()] {
        input.extend_from_slice(part.as_bytes());
        input.push(0);
    }
    input.extend_from_slice(&address.since_ms.to_be_bytes());
    input
}

/// Learns a room member's node from a frame `publisher` published on
/// [`ADDRESS_CHANNEL`]. Anything that does not verify is dropped.
pub fn receive_announcement(publisher: &str, payload: &[u8]) {
    let Ok(claim) = serde_json::from_slice::<SignedAddress>(payload) else {
        return;
    };
    if let Some((account, address)) = claim.verify(publisher) {
        if book().learn(&account, address) {
            ANSWER_DUE.store(true, Ordering::Release);
        }
    }
}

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
    fn a_signed_address_counts_only_from_the_node_it_names() {
        let signer = SigningKey::from_bytes(&[7; 32]);
        let account = AccountId::of_signer(&signer);
        let signed = || SignedAddress::sign(&signer, at("node-a", 5));
        assert_eq!(signed().verify("node-a"), Some((account, at("node-a", 5))));
        assert_eq!(signed().verify("node-b"), None);

        let mut forged = signed();
        forged.address.since_ms = 6;
        assert_eq!(forged.verify("node-a"), None);
        let mut borrowed = signed();
        borrowed.account = AccountId::new(hex::encode([9; 32]));
        assert_eq!(borrowed.verify("node-a"), None);
    }

    #[test]
    fn an_account_nobody_announced_has_no_node() {
        let book = NodeAddresses::default();
        assert_eq!(book.node_of(&AccountId::new("stranger")), None);
    }
}
