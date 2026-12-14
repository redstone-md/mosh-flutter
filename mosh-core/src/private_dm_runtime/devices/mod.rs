//! Independent linked MLS clients in one DM, ADR 0030.
mod admission;
#[cfg(test)]
mod authorization_tests;
mod discovery;
#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod held_contacts_tests;
mod history;
mod live;
mod node;
mod proof;
mod reach;
mod receipts;
mod recovery;
mod rejoin;
mod revocation;
mod runtime;
mod sibling_holds;
mod types;

pub(super) use identity_session::Advertisement;
pub(super) use live::DeviceSignature;
pub(super) use node::{DeviceNode, MossDeviceNode};
pub(super) use proof::LocalClaimSigner;
pub(super) use runtime::DeviceDmLink;
pub(crate) use types::DeviceMembership;
pub(super) const DEVICE_CHANNEL: &str = "mosh-dm-devices-v1";
const RETRY_MS: u64 = 2_000;
const INVALID: &str = "invalid DM device authorization";
const NO_DEVICE_PEERS: &str = "no admitted DM device is reachable";
const MAX_PACKET_BYTES: usize = 128 * 1024;
const DM_USERS: usize = 2;
const INITIAL_CLIENTS: usize = DM_USERS;

pub(super) fn invalid() -> super::PrivateDmRuntimeError {
    super::PrivateDmRuntimeError::Codec(INVALID.into())
}

#[cfg(test)]
mod asymmetric_recovery_tests;
mod history_metadata;
#[cfg(test)]
mod history_metadata_tests;
#[cfg(test)]
mod identity_advertisement_tests;
mod identity_session;
#[cfg(test)]
mod linked_chat_tests;
#[cfg(test)]
pub(super) mod linked_fixture;
#[cfg(test)]
mod local_claim_tests;
#[cfg(test)]
mod node_tests;
#[cfg(test)]
mod unjoined_record_tests;
#[cfg(test)]
mod verification_tests;
