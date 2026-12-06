//! A member removed between two of another member's looks at the members
//! (MOSH-187, ADR 0059): around a contact's admission, or while a member is
//! away. No member may sit in the room the leaver can still find, even
//! before a new secret reaches it, so each test holds the new secret back.

use super::*;

/// Alice, Bob and Carol in a group on Moss, each trusting the others and
/// Dave, who is not in it yet.
struct Joining {
    nets: Nets,
    members: [Member; 4],
    group: GroupCreated,
    /// The room Carol knows.
    known: String,
}

impl Joining {
    /// Dave reaches the others directly, or only at his onion.
    fn new(dave_direct: bool) -> Self {
        let nets = Nets::new();
        let [mut alice, mut bob, mut carol, dave] = [(); 4].map(|_| nets.member());
        for (a, b) in [(&alice, &bob), (&alice, &carol), (&bob, &carol)] {
            nets.befriend(a, b);
        }
        for other in [&alice, &bob, &carol] {
            if dave_direct {
                nets.befriend(&dave, other);
            } else {
                nets.tor
                    .link_both(&dave.account, &other.account, PeerTransport::Direct);
                dave.trust(other, true);
                other.trust(&dave, true);
            }
        }
        let group = create(&mut alice);
        join(&mut bob, &group.invite_uri);
        settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
        join(&mut carol, &group.invite_uri);
        let three = &mut [&mut alice, &mut bob, &mut carol];
        settle(three, &group.group_id, three_joined);
        let known = nets.direct.rooms_opened(&carol.account).pop().unwrap();
        Self {
            nets,
            members: [alice, bob, carol, dave],
            group,
            known,
        }
    }

    /// Alice and Bob's route claims, and with them any new room secret,
    /// stop reaching Dave on `net`.
    fn hold_back_secrets(&self, net: &MemoryNet) {
        let [alice, bob, _, dave] = &self.members;
        for member in [alice, bob] {
            net.drop_frames(&member.account, &dave.account, |_, bytes| {
                bytes.windows(12).any(|word| word == b"MemberRoutes")
            });
        }
    }

    /// Polls Alice and Bob, and lets Carol send what she has, until both
    /// count `count` members. Dave is left alone.
    fn settle_without_dave(&mut self, count: usize) {
        let [alice, bob, carol, _] = &mut self.members;
        for _ in 0..20 {
            let _ = carol.runtime.list();
            let counts = [&mut *alice, &mut *bob]
                .map(|member| member.runtime.poll(&self.group.group_id).unwrap());
            if counts.iter().all(|snapshot| snapshot.member_count == count) {
                return;
            }
        }
        panic!("Alice and Bob did not reach {count} members");
    }

    /// Carol leaves while Dave joins, so Alice takes both in one turn, and
    /// the three settle.
    fn admit_dave_as_carol_leaves(&mut self) {
        let (group, invite) = (&self.group.group_id, &self.group.invite_uri);
        let [alice, bob, carol, dave] = &mut self.members;
        carol.runtime.close(group).unwrap();
        join(dave, invite);
        settle(&mut [alice, bob, dave], group, three_joined);
    }

    /// The room `member` last opened on Moss.
    fn last_room(&self, member: usize) -> Option<String> {
        self.nets
            .direct
            .rooms_opened(&self.members[member].account)
            .pop()
    }

    /// Whether Dave ever sat in the room Carol knows.
    fn dave_found_carols_room(&self) -> bool {
        self.nets
            .direct
            .rooms_opened(&self.members[3].account)
            .contains(&self.known)
    }
}

// The admin may take a departure and a joiner's KeyPackage in one turn,
// before it looked at the members again.
#[test]
fn a_contact_admitted_as_a_member_leaves_never_sits_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.hold_back_secrets(&joining.nets.direct);

    joining.admit_dave_as_carol_leaves();

    assert!(
        !joining.dave_found_carols_room(),
        "Dave sat in the room Carol still knows"
    );
}

// With nothing lost, the joiner learns the secret drawn after the departure
// and sits with the others.
#[test]
fn a_contact_admitted_as_a_member_leaves_sits_in_the_others_new_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.admit_dave_as_carol_leaves();

    let group = joining.group.group_id.clone();
    let [alice, bob, _, dave] = &mut joining.members;
    for _ in 0..4 {
        for member in [&mut *alice, &mut *bob, &mut *dave] {
            member.runtime.poll(&group).unwrap();
        }
    }

    let dave_room = joining.last_room(3);
    assert_eq!(dave_room, joining.last_room(0));
    assert_ne!(dave_room.as_ref(), Some(&joining.known));
}

// Dave's first look at the members comes after a commit that removed one,
// so the secret his Welcome carried is stale before he ever looks.
#[test]
fn a_newcomer_that_hears_of_a_removal_with_its_welcome_never_sits_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(false);
    let group = joining.group.group_id.clone();
    join(&mut joining.members[3], &joining.group.invite_uri.clone());
    joining.settle_without_dave(4);
    joining.hold_back_secrets(&joining.nets.tor);
    joining.members[2].runtime.close(&group).unwrap();
    joining.settle_without_dave(3);

    let dave = &mut joining.members[3];
    for _ in 0..2 {
        dave.runtime.poll(&group).unwrap();
    }

    assert_eq!(dave.runtime.poll(&group).unwrap().member_count, 3);
    assert!(
        !joining.dave_found_carols_room(),
        "Dave sat in the room Carol still knows"
    );
}

// Bob is away while Carol joins with the room's secret in her Welcome and
// leaves again: both commits reach him in one step, so the members he sees
// on his next look are the ones he saw before.
#[test]
fn a_member_away_while_another_joined_and_left_does_not_stay_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let [mut alice, mut bob, mut carol] = [(); 3].map(|_| nets.member());
    for (a, b) in [(&alice, &bob), (&alice, &carol), (&bob, &carol)] {
        nets.befriend(a, b);
    }
    let group = create(&mut alice);
    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    let known = nets.direct.rooms_opened(&bob.account).pop().unwrap();
    nets.direct
        .drop_frames(&alice.account, &bob.account, |_, bytes| {
            bytes.windows(12).any(|word| word == b"MemberRoutes")
        });

    join(&mut carol, &group.invite_uri);
    settle(&mut [&mut alice, &mut carol], &group.group_id, counted(3));
    carol.runtime.close(&group.group_id).unwrap();
    for _ in 0..4 {
        let _ = carol.runtime.list();
        alice.runtime.poll(&group.group_id).unwrap();
    }
    let snapshot = bob.runtime.poll(&group.group_id).unwrap();

    assert_eq!(snapshot.member_count, 2);
    assert!(
        !nets.direct.open_room_names(&bob.account).contains(&known),
        "Bob stayed in the room Carol still knows"
    );
}

fn counted(count: usize) -> impl Fn(&[GroupSnapshot]) -> bool {
    move |snapshots| {
        snapshots
            .iter()
            .all(|snapshot| snapshot.member_count == count)
    }
}
