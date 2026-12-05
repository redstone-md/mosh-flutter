//! Trust is each member's own: a member that trusts everyone keeps the group
//! on Moss while two others, who hide from each other, keep it off. Each
//! member says which way it takes, so a frame reaches a member off Moss over
//! Tor even while the room on Moss is busy (ADR 0059).

use super::*;

/// Alice and Dave trust everyone; Bob and Carol trust Alice and Dave, but
/// not each other.
fn mixed_group(nets: &Nets) -> (Member, Member, Member, Member, String) {
    let (mut alice, bob, carol, dave) =
        (nets.member(), nets.member(), nets.member(), nets.member());
    for (a, b) in [
        (&alice, &bob),
        (&alice, &carol),
        (&alice, &dave),
        (&dave, &bob),
        (&dave, &carol),
    ] {
        nets.befriend(a, b);
    }
    nets.link(&bob, &carol);
    let group = create(&mut alice);
    let mut admitted = vec![alice];
    for (count, mut joiner) in [(2, dave), (3, bob), (4, carol)] {
        join(&mut joiner, &group.invite_uri);
        admitted.push(joiner);
        let mut members: Vec<&mut Member> = admitted.iter_mut().collect();
        settle(&mut members, &group.group_id, |snapshots| {
            snapshots
                .iter()
                .all(|snapshot| snapshot.member_count == count)
        });
    }
    let [alice, dave, bob, carol] = <[Member; 4]>::try_from(admitted).ok().unwrap();
    (alice, bob, carol, dave, group.group_id)
}

#[test]
fn members_hiding_from_each_other_hear_a_member_who_trusts_everyone() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob, mut carol, mut dave, group) = mixed_group(&nets);
    assert_eq!(nets.direct.open_rooms(&alice.account), 1);
    assert_eq!(nets.direct.open_rooms(&bob.account), 0);
    assert_eq!(nets.direct.open_rooms(&carol.account), 0);

    alice.runtime.send(&group, "from moss".into()).unwrap();
    bob.runtime.send(&group, "from tor".into()).unwrap();
    let members = &mut [&mut alice, &mut bob, &mut carol, &mut dave];
    settle(members, &group, heard("from moss"));
    settle(members, &group, heard("from tor"));

    assert_eq!(nets.direct.open_rooms(&bob.account), 0);
    assert_eq!(nets.direct.open_rooms(&carol.account), 0);
}
