//! The rooms own devices meet in, to learn each other's node (ADR 0059).
//!
//! A node id is new with every node, so a linked device cannot dial its
//! sibling by account. Instead both join a room named after a secret only
//! own devices hold, and the node's announcer tells the room where each
//! runs. Pairing uses a room named after the QR secret, which both sides
//! hold from the scan on; the approval hands the joining device the key of
//! the lasting own-devices room. Names are hashes, so the tracker learns
//! neither secret.
use std::collections::BTreeSet;

use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};

use super::identity::LocalIdentity;
use super::qr::PairingQr;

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
        .collect()
}

fn room(context: &[u8], secret: &[u8; 32]) -> String {
    let digest = Sha256::new()
        .chain_update(context)
        .chain_update(secret)
        .finalize();
    format!("mosh-devices/{}", hex::encode(&digest[..16]))
}
