//! Two joiners admitted at once: the commit that admits the second goes
//! out before the first's Welcome takes it into the room, and the test net,
//! unlike Moss, replays no earlier frames to a newcomer. The first catches
//! up through the ResyncRequest every non-admin member sends with its name
//! sync, which the admin answers from its commit log, so the admin needs a
//! store, as it always has in the app.

use super::*;

#[test]
fn two_contacts_joining_at_once_both_see_the_whole_group() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob, mut carol) = (nets.stored_member(), nets.member(), nets.member());
    for (a, b) in [(&alice, &bob), (&alice, &carol), (&bob, &carol)] {
        nets.befriend(a, b);
    }
    let group = create(&mut alice);
    join(&mut bob, &group.invite_uri);
    join(&mut carol, &group.invite_uri);
    let id = group.group_id;
    settle(&mut [&mut alice, &mut bob, &mut carol], &id, three_joined);

    carol.runtime.send(&id, "all here".into()).unwrap();
    settle(
        &mut [&mut alice, &mut bob, &mut carol],
        &id,
        heard("all here"),
    );
}
