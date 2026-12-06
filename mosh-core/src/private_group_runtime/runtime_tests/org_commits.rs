use super::super::org_commits::FALLBACK_COMMIT_DELAY_MS as DELAY;
use super::super::room_secret::RoomSecret;
use super::org_fixture::*;
use super::*;

#[test]
fn two_online_admins_commit_a_departure_once() {
    let _guard = locked();
    for b_designated in [false, true] {
        let mut org = TwoAdmins::open("once", b_designated);
        let start = org.epoch(0);
        let leaver = crate::account_id::AccountId::of_signer(&org.leaver_key).into_string();
        let departure = org.departure();
        org.deliver(0, departure.clone());
        org.deliver(1, departure);
        org.pump(0, 0);
        org.pump(1, 0);
        org.relay(start);
        // Long past every fallback: the second admin saw the removal land.
        org.pump(0, 10 * DELAY);
        org.pump(1, 10 * DELAY);
        org.relay(start);
        assert_converged(&mut org, start, &leaver);
    }
}

#[test]
fn a_revocation_is_kicked_once_by_the_designated_admin() {
    let _guard = locked();
    for b_designated in [false, true] {
        let mut org = TwoAdmins::open("kick", b_designated);
        let start = org.epoch(0);
        let revoked = org.member_peer.clone();
        org.put_roster(2, false);
        org.pump(0, 0);
        org.pump(1, 0);
        org.relay(start);
        org.pump(0, 10 * DELAY);
        org.pump(1, 10 * DELAY);
        org.relay(start);
        let landed = org.commit_at(0, start).expect("the kick landed");
        assert_eq!(org.commit_at(1, start), Some(landed), "one kick, not two");
        for i in 0..2 {
            assert_eq!(org.epoch(i), start + 1);
            assert!(!org.admin(i).crypto.member_identities().contains(&revoked));
        }
    }
}

#[test]
fn the_next_admin_commits_a_departure_only_after_its_delay() {
    let _guard = locked();
    // `b` is designated and never hears the departure.
    let mut org = TwoAdmins::open("fallback", true);
    let start = org.epoch(0);
    let leaver = crate::account_id::AccountId::of_signer(&org.leaver_key).into_string();
    let departure = org.departure();
    org.deliver(0, departure);
    org.pump(0, 1_000);
    assert_eq!(org.epoch(0), start, "the fallback admin waits");
    org.pump(0, 1_000 + DELAY - 1);
    assert_eq!(org.epoch(0), start, "and not a millisecond less");
    org.pump(0, 1_000 + DELAY);
    assert_eq!(org.epoch(0), start + 1, "then commits the departure");
    assert!(!org.admin(0).crypto.member_identities().contains(&leaver));
}

#[test]
fn the_fallback_still_removes_the_leaver_after_an_unrelated_commit() {
    let _guard = locked();
    let mut org = TwoAdmins::open("stale", true);
    let start = org.epoch(0);
    let leaver = crate::account_id::AccountId::of_signer(&org.leaver_key).into_string();
    let departure = org.departure();
    org.deliver(0, departure);
    org.pump(0, 0);
    // `b` missed the departure but commits something else meanwhile, so the
    // leaver's proposal no longer matches the epoch.
    let mut extra = MlsSessionCrypto::new("extra").unwrap();
    let package = extra.key_package_bytes().unwrap();
    let add = org.b.crypto.add_members(&[package.as_slice()]).unwrap();
    org.b.log_commit(start, &add.commit_bytes);
    org.relay(start);
    assert_eq!(org.epoch(0), start + 1);
    org.pump(0, DELAY);
    assert_eq!(org.epoch(0), start + 2);
    assert!(!org.admin(0).crypto.member_identities().contains(&leaver));
}

/// A roster that cannot be read for a moment is no answer: queued work
/// waits for the next pump instead of being dropped for good.
#[test]
fn a_failed_roster_read_keeps_queued_commits() {
    let _guard = locked();
    // `b` is designated and hears nothing, so `a` holds both changes.
    let mut org = TwoAdmins::open("unreadable", true);
    let start = org.epoch(0);
    let leaver = crate::account_id::AccountId::of_signer(&org.leaver_key).into_string();
    let departure = org.departure();
    org.deliver(0, departure);
    let joiner = org.joiner_key.clone();
    let (frame, package) = org.key_package(&joiner);
    org.deliver(0, frame);
    org.pump(0, 0);
    org.stores[0]
        .put_org_roster(&org_key_hex(), b"unreadable")
        .unwrap();
    org.pump(0, DELAY);
    assert_eq!(org.epoch(0), start, "nothing commits without a roster");
    org.put_roster(1, true);
    org.pump(0, DELAY);
    assert_eq!(
        org.epoch(0),
        start + 2,
        "both changes survive the failed read"
    );
    let crypto = &org.admin(0).crypto;
    assert!(!crypto.member_identities().contains(&leaver));
    assert!(crypto.key_package_signer_is_member(&package).unwrap());
}

/// The removal commit and the retired room secret are stored together, so a
/// crash before the next record write cannot bring the old secret back
/// (MOSH-187).
#[test]
fn a_removal_is_stored_with_the_retired_room_secret() {
    let _guard = locked();
    let mut org = TwoAdmins::open("stored-retire", false);
    let start = org.epoch(0);
    for i in 0..2 {
        let store = org.stores[i].clone();
        org.admin(i).write_extra(&store).unwrap();
        assert!(org
            .stored_room_secret(i)
            .is_some_and(|held| !held.is_stale()));
    }
    let departure = org.departure();
    org.deliver(0, departure);
    org.pump(0, 0);
    org.relay(start);
    assert_eq!(org.epoch(1), start + 1);

    // Admin 0 committed the removal, admin 1 received it.
    for i in 0..2 {
        let stored = org
            .stored_room_secret(i)
            .expect("the record keeps a secret");
        assert!(
            stored.is_stale(),
            "admin {i}'s stored secret outlived the removal"
        );
    }
}

/// A secret handed on as drawn in an epoch still to come would outrank every
/// secret drawn later and outlive every removal (MOSH-187).
#[test]
fn a_secret_handed_on_from_a_later_epoch_does_not_outlive_a_removal() {
    let _guard = locked();
    let mut org = TwoAdmins::open("future-secret", false);
    let start = org.epoch(1);
    org.admin(0).room_secret = Some(RoomSecret::drawn("future".into(), u64::MAX));
    let sealed = org.admin(0).share_room();
    org.admin(1).adopt_room(sealed.as_deref());
    let departure = org.departure();
    org.deliver(0, departure);
    org.pump(0, 0);
    org.relay(start);
    assert_eq!(org.epoch(1), start + 1);

    let held = org.admin(1).fresh_room_secret();
    assert!(
        held.is_none_or(|held| held.bare() != b"future"),
        "the handed-on secret outlived the removal"
    );
}
