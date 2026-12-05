//! A group's room on Moss is named after a secret only admitted members
//! hold, so an invitation alone leads nowhere on the direct net (ADR 0059).
//! The adversary here is a raw endpoint, not a well-behaved runtime: it
//! opens every room name it can derive and listens.

use super::*;

/// A direct-net endpoint for someone holding `group`'s invitation, linked
/// to `members` and listening in every room the invitation names.
fn eavesdropper(nets: &Nets, members: &[&Member], group: &GroupCreated) -> Arc<dyn DmTransport> {
    let account = "eavesdropper";
    let endpoint = nets.direct.endpoint(account);
    for member in members {
        nets.direct
            .link_both(account, &member.account, PeerTransport::Direct);
    }
    for name in [&group.mesh_id, &group.group_id] {
        endpoint.open_room(name, &[], 0, None).unwrap();
    }
    endpoint
}

#[test]
fn an_invitation_alone_finds_no_member_on_the_direct_net() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.befriend(&alice, &bob);
    let group = create(&mut alice);
    let holder = eavesdropper(&nets, &[&alice, &bob], &group);
    alice.runtime.poll(&group.group_id).unwrap();

    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    alice.runtime.send(&group.group_id, "hello".into()).unwrap();
    settle(&mut [&mut alice, &mut bob], &group.group_id, heard("hello"));

    assert!(holder.drain().is_empty());
    assert!(nets.direct.open_rooms(&alice.account) > 0);
    assert_eq!(
        nets.direct.rooms_opened(&alice.account),
        nets.direct.rooms_opened(&bob.account)
    );
    assert_eq!(nets.tor.stream_attempts(&bob.account), 0);
}

// A busy group of trusted contacts never misses Moss, but an invitation
// may reach someone who hides from its admin: the admin listens on Tor.
#[test]
fn a_stranger_holding_the_invitation_reaches_the_admin_of_a_busy_trusted_group() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob, mut carol) = (nets.member(), nets.member(), nets.member());
    nets.befriend(&alice, &carol);
    nets.link(&alice, &bob);
    nets.link(&bob, &carol);
    let group = create(&mut alice);
    join(&mut carol, &group.invite_uri);
    settle(&mut [&mut alice, &mut carol], &group.group_id, both_joined);
    carol.runtime.send(&group.group_id, "busy".into()).unwrap();
    settle(
        &mut [&mut alice, &mut carol],
        &group.group_id,
        heard("busy"),
    );
    // A new process: Moss is busy, so nothing of the group's own asks for Tor.
    nets.tor.stop_on_demand(&alice.account);
    alice.runtime.poll(&group.group_id).unwrap();

    join(&mut bob, &group.invite_uri);
    let members = &mut [&mut alice, &mut bob, &mut carol];
    settle(members, &group.group_id, three_joined);
    assert!(nets.direct.rooms_opened(&bob.account).is_empty());
}

fn three_joined(snapshots: &[GroupSnapshot]) -> bool {
    snapshots.iter().all(|snapshot| snapshot.member_count == 3)
}

// The inviter's signature vouches for the inviter alone: until the Welcome
// and the members' claims show who else is in the group, the joiner keeps
// the group off Moss, and a stranger in it keeps it off after.
#[test]
fn a_trusted_inviter_takes_the_joiner_onto_moss_only_once_every_member_is_trusted() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob, mut carol) = (nets.member(), nets.member(), nets.member());
    nets.befriend(&alice, &bob);
    nets.befriend(&alice, &carol);
    nets.link(&bob, &carol);
    let group = create(&mut alice);
    join(&mut carol, &group.invite_uri);
    settle(&mut [&mut alice, &mut carol], &group.group_id, both_joined);

    join(&mut bob, &group.invite_uri);
    let members = &mut [&mut alice, &mut bob, &mut carol];
    settle(members, &group.group_id, three_joined);
    assert!(nets.direct.rooms_opened(&bob.account).is_empty());
    assert_eq!(nets.direct.all_publish_attempts(&bob.account), 0);

    bob.trust(&carol, true);
    carol.trust(&bob, true);
    nets.direct.introduce(&bob.account, &carol.account);
    nets.direct.introduce(&carol.account, &bob.account);
    for member in [&mut alice, &mut bob, &mut carol] {
        member.runtime.poll(&group.group_id).unwrap();
    }
    assert_eq!(nets.direct.open_rooms(&bob.account), 1);
    assert_eq!(
        nets.direct.rooms_opened(&bob.account).last(),
        nets.direct.rooms_opened(&alice.account).last()
    );
}
