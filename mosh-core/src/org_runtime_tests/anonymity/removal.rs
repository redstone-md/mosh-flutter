//! A member that left the roster keeps the room secret it knew, so no
//! member takes a secret drawn before a removal it may not have seen from
//! a sender that has not seen it either (ADR 0059). In each case Alice, the
//! admin, has not seen Carol leave and hands Dave the secret she drew
//! before: Carol still holds it, so Dave must never meet anyone in its room.

use super::*;

/// Alice, Carol and Dave trusting each other, the bundle, and the roster
/// before (v1) and after (v2) Carol leaves.
struct Removal {
    nets: Nets,
    alice: Member,
    dave: Member,
    _carol: Member,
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
            _carol: carol,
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
