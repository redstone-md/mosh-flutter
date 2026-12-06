//! The rooms own devices meet in, to learn each other's node (ADR 0059).
//!
//! A node id is new with every node, so a linked device cannot dial its
//! sibling by account. Instead both join a room named after a secret only
//! own devices hold, and the node's announcer tells the room where each
//! runs. Pairing uses a room named after the QR secret, which both sides
//! hold from the scan on; the approval hands the joining device the key of
//! the lasting own-devices room. Names are hashes, so the tracker learns
//! neither secret. A revocation replaces the own-devices room key, and the
//! roster notice hands the new one to the remaining devices only.
use std::collections::BTreeSet;

use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};

use super::identity::LocalIdentity;
use super::qr::PairingQr;
use super::types::DeviceDescriptor;

const PAIRING: &[u8] = b"mosh-device-pairing-room-v1\0";
const DEVICES: &[u8] = b"mosh-own-devices-room-v1\0";

pub(crate) fn new_room_key() -> [u8; 32] {
    let mut key = [0; 32];
    OsRng.fill_bytes(&mut key);
    key
}

/// Every room this device needs now: the own-devices room once it has a
/// key, and the pairing room of each QR still in flight.
pub(crate) fn wanted(record: &LocalIdentity, exchange: Option<&PairingQr>) -> BTreeSet<String> {
    let pairing = [
        exchange,
        record.pending.as_ref().map(|pending| &pending.qr),
        record.delivery.as_ref().map(|delivery| &delivery.qr),
        record.receipt.as_ref().map(|receipt| &receipt.qr),
    ];
    pairing
        .into_iter()
        .flatten()
        .map(|qr| room(PAIRING, &qr.secret))
        .chain(record.devices_room.map(|key| room(DEVICES, &key)))
        .chain(record.retired_devices_room.map(|key| room(DEVICES, &key)))
        .collect()
}

/// A revocation draws a new own-devices room key, as the revoked device
/// holds the old one and would keep learning where its former siblings
/// run. The old room stays joined until every remaining device has the
/// new key, so a sibling that is offline now still finds this device.
pub(crate) fn rotate(record: &mut LocalIdentity) {
    if let Some(old) = record.devices_room.replace(new_room_key()) {
        record.retired_devices_room.get_or_insert(old);
    }
}

/// The own-devices room key a roster notice to `recipient` carries: only a
/// device that is still in the roster gets it.
pub(crate) fn key_for(record: &LocalIdentity, recipient: &DeviceDescriptor) -> Option<[u8; 32]> {
    let devices = record.roster.devices().ok()?;
    devices
        .contains(recipient)
        .then_some(record.devices_room)
        .flatten()
}

/// Takes the key a sibling's roster notice carries. The room this device
/// was in is left: the sibling that rotated keeps it for the others.
pub(crate) fn adopt(record: &mut LocalIdentity, key: Option<[u8; 32]>) {
    if key.is_some() {
        record.devices_room = key;
    }
}

/// Drops the retired room once no device still in the roster waits for
/// the new key.
pub(crate) fn settle(record: &mut LocalIdentity) {
    let Ok(devices) = record.roster.devices() else {
        return;
    };
    let waiting = record
        .roster_delivery
        .iter()
        .any(|device| devices.contains(device));
    if !waiting {
        record.retired_devices_room = None;
    }
}

fn room(context: &[u8], secret: &[u8; 32]) -> String {
    let digest = Sha256::new()
        .chain_update(context)
        .chain_update(secret)
        .finalize();
    format!("mosh-devices/{}", hex::encode(&digest[..16]))
}
