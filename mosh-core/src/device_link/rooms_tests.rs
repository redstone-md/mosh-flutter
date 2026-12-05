//! A revoked device loses the room its former siblings meet in.
use super::identity::LocalIdentity;
use super::rooms::{adopt, key_for, rotate, settle, wanted};
use super::types::DeviceDescriptor;
use crate::device_link::identity::DeviceIdentity;
use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::collections::BTreeSet;
use std::sync::Arc;

struct Account {
    revoker: LocalIdentity,
    sibling: LocalIdentity,
    revoked: LocalIdentity,
    sibling_device: DeviceDescriptor,
    _dir: TempDirectory,
}

/// Three linked devices in one own-devices room; the first revokes the
/// third and owes both others its roster notice, as `revoke` leaves it.
fn revocation() -> Account {
    let dir = TempDirectory::new("mosh-devices-room-rotation");
    let identity = |name: &str| {
        let store = Persistence::open_with_dek(&dir.path().join(name), rand::random()).unwrap();
        let account = hex::encode(SigningKey::generate(&mut OsRng).verifying_key().as_bytes());
        DeviceIdentity::open(Arc::new(store), &account).unwrap()
    };
    let [first, second, third] = ["first", "second", "third"].map(identity);
    let roster = first
        .roster()
        .extend(second.device().clone(), &first.key())
        .unwrap()
        .extend(third.device().clone(), &first.key())
        .unwrap();
    let room = Some(super::rooms::new_room_key());
    let [mut revoker, mut sibling, mut revoked] =
        [&first, &second, &third].map(|device| device.record.clone());
    for record in [&mut revoker, &mut sibling, &mut revoked] {
        record.roster = roster.clone();
        record.devices_room = room;
    }
    revoker.roster_delivery = vec![second.device().clone(), third.device().clone()];
    revoker.roster = roster
        .revoke(&third.device().device_id, &first.key())
        .unwrap();
    rotate(&mut revoker);
    Account {
        revoker,
        sibling,
        revoked,
        sibling_device: second.device().clone(),
        _dir: dir,
    }
}

fn rooms(record: &LocalIdentity) -> BTreeSet<String> {
    wanted(record, None)
}

#[test]
fn only_the_remaining_device_gets_the_new_room_key() {
    let mut account = revocation();
    let revoked_device = account.revoked.device.clone();
    assert_eq!(key_for(&account.revoker, &revoked_device), None);

    let key = key_for(&account.revoker, &account.sibling_device);
    assert!(key.is_some());
    adopt(&mut account.sibling, key);
    assert!(
        rooms(&account.sibling).is_disjoint(&rooms(&account.revoked)),
        "the sibling left the room the revoked device knows"
    );
}

#[test]
fn the_revoker_keeps_the_old_room_until_every_remaining_device_has_the_new_key() {
    let mut account = revocation();
    assert!(
        !rooms(&account.revoker).is_disjoint(&rooms(&account.revoked)),
        "an offline sibling still finds the revoker in the old room"
    );

    settle(&mut account.revoker);
    assert_eq!(
        rooms(&account.revoker).len(),
        2,
        "the sibling has not acked"
    );

    let sibling = account.sibling_device.device_id.clone();
    account
        .revoker
        .roster_delivery
        .retain(|device| device.device_id != sibling);
    settle(&mut account.revoker);
    assert!(
        rooms(&account.revoker).is_disjoint(&rooms(&account.revoked)),
        "an unacknowledged notice to the revoked device holds nothing up"
    );
    assert_eq!(rooms(&account.revoker).len(), 1);
}
