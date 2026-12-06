//! Who holds the name of a group's room on Moss (ADR 0059): a member who
//! left cannot follow the room, and a member admitted while the group was
//! off Moss learns it once the group comes back.

use super::*;
use crate::private_dm_runtime::transport::memory::MemoryTransport;

fn last_room(nets: &Nets, member: &Member) -> Option<String> {
    nets.direct.rooms_opened(&member.account).last().cloned()
}

/// A node that knows `room`'s name, reaches `members` directly and sits in
/// the room.
fn listen_in(nets: &Nets, room: &str, members: [&Member; 2]) -> Arc<MemoryTransport> {
    let listener = nets.direct.endpoint("carol-after-leaving");
    for member in members {
        nets.direct.link_both(
            "carol-after-leaving",
            &member.account,
            PeerTransport::Direct,
        );
    }
    listener.open_room(room, &[], 0, None).unwrap();
    listener
}

#[test]
fn a_member_who_left_cannot_find_the_room_the_others_move_to() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob, mut carol) = (nets.member(), nets.member(), nets.member());
    for (a, b) in [(&alice, &bob), (&alice, &carol), (&bob, &carol)] {
        nets.befriend(a, b);
    }
    let group = create(&mut alice);
    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    join(&mut carol, &group.invite_uri);
    let members = &mut [&mut alice, &mut bob, &mut carol];
    settle(members, &group.group_id, three_joined);
    let known = last_room(&nets, &carol).unwrap();
    assert_eq!(last_room(&nets, &alice).as_ref(), Some(&known));
    // Carol keeps the old name and listens there after she leaves.
    let listener = listen_in(&nets, &known, [&alice, &bob]);

    carol.runtime.close(&group.group_id).unwrap();
    let moved = |nets: &Nets, alice: &Member, bob: &Member| {
        let room = last_room(nets, alice);
        room.as_ref() != Some(&known) && room == last_room(nets, bob)
    };
    for _ in 0..20 {
        let _ = carol.runtime.list();
        let snapshots = [&mut alice, &mut bob].map(|m| m.runtime.poll(&group.group_id).unwrap());
        if snapshots.iter().all(|s| s.member_count == 2) && moved(&nets, &alice, &bob) {
            break;
        }
    }
    assert!(
        moved(&nets, &alice, &bob),
        "the room did not move: {:?} {:?} {:?} {:?}",
        nets.direct.rooms_opened(&alice.account),
        nets.direct.rooms_opened(&bob.account),
        alice.runtime.poll(&group.group_id).unwrap().member_count,
        bob.runtime.poll(&group.group_id).unwrap().member_count,
    );
    listener.drain();

    alice.runtime.send(&group.group_id, "after".into()).unwrap();
    settle(&mut [&mut alice, &mut bob], &group.group_id, heard("after"));
    assert!(listener.drain().is_empty());
    assert_eq!(nets.direct.open_rooms(&alice.account), 1);
}

#[test]
fn a_member_admitted_off_moss_gets_the_room_once_the_group_is_back_on_moss() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.link(&alice, &bob);
    let group = create(&mut alice);
    alice.wait(Duration::from_secs(31));
    alice.runtime.poll(&group.group_id).unwrap();
    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    assert!(nets.direct.rooms_opened(&bob.account).is_empty());

    nets.befriend(&alice, &bob);
    for _ in 0..4 {
        alice.runtime.poll(&group.group_id).unwrap();
        bob.runtime.poll(&group.group_id).unwrap();
    }

    assert_eq!(nets.direct.open_rooms(&bob.account), 1);
    assert_eq!(last_room(&nets, &bob), last_room(&nets, &alice));
}

// A group of trusted contacts with no room name yet reaches each member's
// node one by one, so its header must not say the members cannot see the
// address (MOSH-173).
#[test]
fn a_trusted_group_without_a_room_name_says_its_members_see_the_address() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.link(&alice, &bob);
    let group = create(&mut alice);
    alice.wait(Duration::from_secs(31));
    alice.runtime.poll(&group.group_id).unwrap();
    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    nets.befriend(&alice, &bob);
    let streamed = nets.direct.stream_attempts(&bob.account);

    bob.runtime
        .send(&group.group_id, "straight".into())
        .unwrap();
    let snapshot = bob.runtime.poll(&group.group_id).unwrap();

    assert!(nets.direct.rooms_opened(&bob.account).is_empty());
    assert!(nets.direct.stream_attempts(&bob.account) > streamed);
    assert!(!snapshot.anonymous, "the header hides a direct frame");
}
