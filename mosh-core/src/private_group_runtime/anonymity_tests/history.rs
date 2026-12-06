//! History recovery in a group off Moss: replies go to the recipient's
//! onion, as no node may be dialled there (ADR 0059).

use super::*;

fn holds(member: &mut Member, group: &str, text: &str) -> bool {
    let snapshot = member.runtime.poll(group).unwrap();
    snapshot.messages.iter().any(|message| message.body == text)
}

#[test]
fn a_member_of_a_group_off_moss_recovers_a_missed_text_over_tor() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.stored_member(), nets.stored_member());
    nets.link(&alice, &bob);
    let group = create(&mut alice);
    alice.runtime.poll(&group.group_id).unwrap();
    join(&mut bob, &group.invite_uri);
    let id = group.group_id.clone();
    settle(&mut [&mut alice, &mut bob], &id, both_joined);

    // Bob's process is gone while Alice writes, and the frame with it.
    alice.runtime.send(&id, "missed".into()).unwrap();
    bob.routes.drain();
    bob.restart();

    for _ in 0..12 {
        alice.runtime.poll(&id).unwrap();
        if holds(&mut bob, &id, "missed") {
            break;
        }
    }
    assert!(holds(&mut bob, &id, "missed"));
    assert_eq!(nets.direct.open_rooms(&alice.account), 0);
    assert_eq!(nets.direct.open_rooms(&bob.account), 0);
}
