//! Where this installation's node runs, told only to a trusted contact
//! (MOSH-178, ADR 0059).
//!
//! The node id is a fresh network key per node, so nobody finds the node by
//! account. A trusted session tells the whole MLS group, the contact's devices
//! and its own, its current node in an encrypted control frame, the way a
//! call tells ICE candidates over its signalling channel. A new node goes at
//! once, and again when the group changed so a device that joined since
//! hears it; an unchanged one again with the next Hello, so a lost frame is
//! repaired. The frame travels the session's ordinary route, so after both
//! sides moved it crosses over Tor.

use super::*;
use crate::node_addresses::NodeAddress;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct AddressClaim {
    pub account: AccountId,
    pub address: NodeAddress,
}

/// What this session last told the group, in which epoch, with which Hello.
#[derive(Default)]
pub(super) struct AddressAdvertisement {
    sent: Option<NodeAddress>,
    epoch: Option<u64>,
    hello_ms: u64,
}

impl AddressAdvertisement {
    /// Whether the counterpart was told a node of this installation.
    pub(super) fn told(&self) -> bool {
        self.sent.is_some()
    }
}

impl PrivateDmSession {
    pub(super) fn pump_node_address(&mut self) {
        if !self.route.trusted {
            self.address = AddressAdvertisement::default();
            return;
        }
        if !self.can_encrypt_for_peer() {
            return;
        }
        let (Some(account), Some(address)) = (
            self.transport.local_account(),
            self.transport.local_address(),
        ) else {
            return;
        };
        let epoch = self.crypto.epoch();
        if self.address.sent.as_ref() == Some(&address)
            && self.address.epoch == epoch
            && self.address.hello_ms == self.last_hello_send_ms
        {
            return;
        }
        let claim = AddressClaim {
            account,
            address: address.clone(),
        };
        let Ok(ciphertext_b64) = self.crypto.encrypt_json(&claim) else {
            return;
        };
        let envelope = ControlEnvelope::NodeAddress {
            session_id: self.session_id.clone(),
            participant_id: self.participant_id.clone(),
            ciphertext_b64,
        };
        let Ok(payload) = serde_json::to_vec(&envelope) else {
            return;
        };
        if self.route_send(ChannelKind::Control, &payload).is_ok() {
            self.address = AddressAdvertisement {
                sent: Some(address),
                epoch,
                hello_ms: self.last_hello_send_ms,
            };
        }
    }

    /// Takes a member's node only for the account that member speaks for.
    /// When the account moved, its dials are asked again.
    pub(super) fn accept_node_address(
        &mut self,
        ciphertext: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        let (body, signer) = self.crypto.decrypt_with_signer(&decode(ciphertext)?)?;
        let claim: AddressClaim = decode_json(&body)?;
        if !self.speaks_for(&signer, &claim.account) {
            return Err(PrivateDmRuntimeError::Codec(
                "node address from another account".into(),
            ));
        }
        if self.transport.learn_address(&claim.account, claim.address) {
            if self.connect_requested_for.as_ref() == Some(&claim.account) {
                self.connect_requested_for = None;
            }
            self.device_connect_requested.remove(&claim.account);
            self.room_discovery_peers = None;
            // A member on a new node may have forgotten ours, as a
            // restarted process does; it hears it again.
            self.address = AddressAdvertisement::default();
        }
        Ok(())
    }

    /// Whether the MLS member `signer` speaks for `account`: once devices
    /// are live, only an authorized device for its own account; before,
    /// only the counterpart the session admitted.
    fn speaks_for(&self, signer: &[u8], account: &AccountId) -> bool {
        if signer == self.crypto.signer_public().as_slice() {
            return false;
        }
        match self.membership.as_ref().filter(|_| self.devices_live()) {
            Some(membership) => {
                membership.call_peer(&hex::encode(signer)).as_ref() == Some(account)
            }
            None => self.peer_account.as_ref() == Some(account),
        }
    }
}
