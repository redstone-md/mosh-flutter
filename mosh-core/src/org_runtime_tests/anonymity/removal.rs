//! A member that left the roster keeps the room secret it knew, so no
//! member takes a secret drawn before a removal it may not have seen from
//! a sender that has not seen it either (ADR 0059). In each case Alice, the
//! admin, has not seen Carol leave and hands Dave the secret she drew
//! before: Carol still holds it, so Dave must never meet anyone in its room.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Alice, Carol and Dave trusting each other, the bundle, and the roster
/// before (v1) and after (v2) Carol leaves.
struct Removal {
    nets: Nets,
    alice: Member,
    dave: Member,
    carol: Member,
    bundle: String,
    v1: Vec<u8>,
    v2: Vec<u8>,
}

impl Removal {
    fn new(seed: u8) -> Self {
        let nets = Nets::new();
        let (alice, dave) = (nets.member(seed, false), nets.member(seed + 1, false));
        let carol = nets.member(seed + 2, false);
        for (a, b) in [(&alice, &dave), (&alice, &carol), (&dave, &carol)] {
            nets.befriend(a, b);
        }
        let all = [
            (alice.name(), "alice", "admin"),
            (carol.name(), "carol", "member"),
            (dave.name(), "dave", "member"),
        ];
        let v1 = roster_wire(&signed_roster(1, &all));
        let v2 = roster_wire(&signed_roster(2, &[all[0], all[2]]));
        Self {
            bundle: bundle_with_door(&alice, &org_key()),
            nets,
            alice,
            dave,
            carol,
            v1,
            v2,
        }
    }

    /// Alice joins on the roster with Carol.
    fn alice_joins(&mut self) {
        self.alice.join(&self.bundle);
        self.alice.runtime.ingest_for_test(&org_key_hex(), &self.v1);
    }

    /// Both take turns, then whether Dave ever opened the room of the
    /// secret Alice drew first.
    fn dave_met_in_the_old_room(&mut self) -> bool {
        for _ in 0..5 {
            self.alice.poll();
            self.dave.poll();
        }
        let alice_rooms = self.nets.direct.rooms_opened(self.alice.name());
        let old = alice_rooms.first().expect("Alice meets on Moss");
        self.nets
            .direct
            .rooms_opened(self.dave.name())
            .contains(old)
    }
}

// Dave waits for his first secret and saw Carol leave; Alice's secret
// reaches him in the same step as the roster without Carol, before any
// turn of his.
#[test]
fn a_member_never_takes_a_secret_drawn_before_a_removal_it_saw() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(72);
    org.alice_joins();
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v1);
    org.dave.poll();
    org.alice.poll();
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v2);

    assert!(!org.dave_met_in_the_old_room());
}

// Dave saw Carol leave, then restarted.
#[test]
fn a_restarted_member_still_refuses_a_secret_drawn_before_a_removal_it_saw() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(75);
    org.alice_joins();
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v1);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v2);
    org.dave.restart(&org.nets);

    assert!(!org.dave_met_in_the_old_room());
}

/// Alice alone on the roster at version 1, then with Dave at `version`.
fn alice_then_dave(org: &Removal, version: u64) -> (Vec<u8>, Vec<u8>) {
    let alice = (org.alice.name(), "alice", "admin");
    let dave = (org.dave.name(), "dave", "member");
    (
        roster_wire(&signed_roster(1, &[alice])),
        roster_wire(&signed_roster(version, &[alice, dave])),
    )
}

// Alice drew her secret, then missed the rosters that added Carol and took
// her off again, and jumped past them. Carol may have the secret from
// another member, so Alice never hands it on.
#[test]
fn a_member_that_jumped_past_rosters_never_hands_on_its_old_secret() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(81);
    let (v1, v3) = alice_then_dave(&org, 3);
    org.alice.join(&org.bundle);
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v1);
    org.alice.poll();
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v3);
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &v3);

    assert!(!org.dave_met_in_the_old_room());
}

// Alice takes the roster that adds Carol and the one that takes her off in
// one go, so she never looked at Carol beside her secret.
#[test]
fn a_member_that_saw_a_removal_at_once_never_hands_on_its_old_secret() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(84);
    let (v1, v3) = alice_then_dave(&org, 3);
    let alice = (org.alice.name(), "alice", "admin");
    let carol = (org.carol.name(), "carol", "member");
    let v2 = roster_wire(&signed_roster(2, &[alice, carol]));
    org.alice.join(&org.bundle);
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v1);
    org.alice.poll();
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v2);
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v3);
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &v3);

    assert!(!org.dave_met_in_the_old_room());
}

// Dave joins after Carol left: the first roster he sees already lacks her.
#[test]
fn a_joiner_past_a_removal_refuses_a_secret_drawn_before_it() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(78);
    org.alice_joins();
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v2);

    assert!(!org.dave_met_in_the_old_room());
}

/// Whether Dave is in the room of the secret Alice drew first now.
fn dave_is_in_the_old_room(org: &Removal) -> bool {
    let alice_rooms = org.nets.direct.rooms_opened(org.alice.name());
    let old = alice_rooms.first().expect("Alice meets on Moss");
    org.nets
        .direct
        .open_room_names(org.dave.name())
        .contains(old)
}

// Dave's store refused to note Carol's removal. He does not take the roster
// without it, so when it comes again after a restart he notes it then.
#[test]
fn a_removal_the_store_refused_is_noted_when_the_roster_comes_again() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(87);
    org.alice_joins();
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v1);
    let refused = org.dave.store.refuse_org_record_writes();
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v2);
    drop(refused);
    org.dave.restart(&org.nets);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &org.v2);

    assert!(!org.dave_met_in_the_old_room());
}

// Dave's record comes from a build that kept no removal version. He holds
// the secret from before Carol was added and taken off again in versions he
// skipped, so nothing he holds tells him she left. The secret counts as
// drawn before a removal at the roster he holds, so he never opens its room
// again.
#[test]
fn a_record_without_a_removal_version_keeps_its_old_room_off_moss() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(90);
    let both = [
        (org.alice.name(), "alice", "admin"),
        (org.dave.name(), "dave", "member"),
    ];
    let v1 = roster_wire(&signed_roster(1, &both));
    let signed_v3 = signed_roster(3, &both);
    org.alice.join(&org.bundle);
    org.alice.runtime.ingest_for_test(&org_key_hex(), &v1);
    org.dave.join(&org.bundle);
    org.dave.runtime.ingest_for_test(&org_key_hex(), &v1);
    for _ in 0..3 {
        org.alice.poll();
        org.dave.poll();
    }
    assert!(dave_is_in_the_old_room(&org), "Dave meets Alice there");
    let store = org.dave.store.clone();
    let stored = store.get_org_record(&org_key_hex()).unwrap().unwrap();
    let mut record: serde_json::Value = serde_json::from_slice(&stored).unwrap();
    record.as_object_mut().unwrap().remove("removed_at");
    store.delete_org(&org_key_hex()).unwrap();
    store.put_org_roster(&org_key_hex(), &signed_v3).unwrap();
    let record = serde_json::to_vec(&record).unwrap();
    store.put_org_record(&org_key_hex(), &record).unwrap();
    org.dave.restart(&org.nets);
    for _ in 0..3 {
        org.dave.poll();
    }

    assert!(!dave_is_in_the_old_room(&org));
}

impl Removal {
    /// All three join on the roster with Carol; Alice draws her first
    /// secret, sees Carol leave and draws the one Carol must never learn.
    fn alice_draws_after_carol_left(&mut self) {
        self.alice_joins();
        for member in [&mut self.dave, &mut self.carol] {
            member.join(&self.bundle);
            member.runtime.ingest_for_test(&org_key_hex(), &self.v1);
        }
        self.alice.poll();
        self.alice.runtime.ingest_for_test(&org_key_hex(), &self.v2);
        self.alice.poll();
    }

    /// Dave and Carol take turns, then whether Carol ever opened the room
    /// of the secret Alice drew after Carol left.
    fn carol_met_in_the_new_room(&mut self) -> bool {
        for _ in 0..4 {
            self.dave.poll();
            self.carol.poll();
        }
        let alice_rooms = self.nets.direct.rooms_opened(self.alice.name());
        assert_eq!(alice_rooms.len(), 2, "Alice drew again after Carol left");
        self.nets
            .direct
            .rooms_opened(self.carol.name())
            .contains(&alice_rooms[1])
    }
}

// Dave has not seen Carol leave when Alice's new secret reaches him. Were
// he to take it, he would seal it to the roster he holds, Carol included.
#[test]
fn a_member_behind_the_sender_never_hands_its_new_secret_to_the_one_who_left() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(93);
    org.alice_draws_after_carol_left();

    assert!(!org.carol_met_in_the_new_room());
}

/// Whether `payload` is an org frame handing `to` the room secret.
fn hands_secret_to(payload: &[u8], to: &AccountId) -> bool {
    let Ok(OrgWire::Signed { payload_b64, .. }) = serde_json::from_slice(payload) else {
        return false;
    };
    let message = decode(&payload_b64).ok();
    let message = message.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    matches!(message, Some(OrgMessage::Room { sealed, .. }) if sealed.contains_key(to))
}

// A build that took any secret let Dave take Alice's new one while he
// still held the roster with Carol. He never seals it to that roster:
// Carol left, so what she does with a secret is no guard.
#[test]
fn a_secret_drawn_under_a_newer_roster_is_never_sealed_to_an_older_one() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut org = Removal::new(96);
    org.alice_draws_after_carol_left();
    let handed = Arc::new(AtomicBool::new(false));
    for net in [&org.nets.direct, &org.nets.tor] {
        let (handed, carol) = (handed.clone(), org.carol.account.clone());
        net.drop_frames(org.dave.name(), org.carol.name(), move |_, payload| {
            handed.fetch_or(hands_secret_to(payload, &carol), Ordering::SeqCst);
            false
        });
    }
    let record = |member: &Member| {
        let stored = member.store.get_org_record(&org_key_hex());
        serde_json::from_slice::<serde_json::Value>(&stored.unwrap().unwrap()).unwrap()
    };
    let mut dave = record(&org.dave);
    dave["room"] = record(&org.alice)["room"].clone();
    let store = org.dave.store.clone();
    let roster = store.get_org_roster(&org_key_hex()).unwrap().unwrap();
    store.delete_org(&org_key_hex()).unwrap();
    store.put_org_roster(&org_key_hex(), &roster).unwrap();
    let dave = serde_json::to_vec(&dave).unwrap();
    store.put_org_record(&org_key_hex(), &dave).unwrap();
    org.dave.restart(&org.nets);
    for _ in 0..4 {
        org.dave.poll();
    }

    assert!(!handed.load(Ordering::SeqCst));
}
