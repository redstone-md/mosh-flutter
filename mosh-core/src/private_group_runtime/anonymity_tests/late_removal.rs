//! A member removed between two of another member's looks at the members
//! (MOSH-187, ADR 0059): around a contact's admission, or while a member is
//! away. No member may sit in the room the leaver can still find, even
//! before a new secret reaches it, so the tests hold the new secret back.

use super::*;

const ALICE: usize = 0;
const BOB: usize = 1;
const CAROL: usize = 2;
const DAVE: usize = 3;

/// Route claims, and with them any new room secret.
const ROUTES: &[u8] = b"MemberRoutes";
const WELCOME: &[u8] = b"\"type\":\"Welcome\"";

/// Alice, Bob and Carol in a group on Moss, each trusting the others and
/// Dave, who is not in it yet.
struct Joining {
    nets: Nets,
    members: [Member; 4],
    group: GroupCreated,
    /// The room Alice, Bob and Carol share.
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

    /// Frames naming `word` from the members at `from` stop reaching the
    /// member at `to` on `net`; an empty `word` lets them through again.
    fn hold_back(&self, net: &MemoryNet, from: &[usize], to: usize, word: &'static [u8]) {
        for &sender in from {
            net.drop_frames(
                &self.members[sender].account,
                &self.members[to].account,
                move |_, bytes| !word.is_empty() && bytes.windows(word.len()).any(|w| w == word),
            );
        }
    }

    fn join(&mut self, member: usize) {
        join(&mut self.members[member], &self.group.invite_uri);
    }

    fn close(&mut self, member: usize) {
        self.members[member]
            .runtime
            .close(&self.group.group_id)
            .unwrap();
    }

    /// Polls the members at `polled` until `done` holds.
    fn settle(&mut self, polled: &[usize], done: impl Fn(&[GroupSnapshot]) -> bool) {
        let mut members: Vec<&mut Member> = self
            .members
            .iter_mut()
            .enumerate()
            .filter(|(index, _)| polled.contains(index))
            .map(|(_, member)| member)
            .collect();
        settle(&mut members, &self.group.group_id, done);
    }

    /// The room `member` last opened on Moss.
    fn last_room(&self, member: usize) -> Option<String> {
        self.nets
            .direct
            .rooms_opened(&self.members[member].account)
            .pop()
    }

    /// Whether `member` ever sat in the room Carol knows.
    fn found_carols_room(&self, member: usize) -> bool {
        self.nets
            .direct
            .rooms_opened(&self.members[member].account)
            .contains(&self.known)
    }
}

fn four_joined(snapshots: &[GroupSnapshot]) -> bool {
    snapshots.iter().all(|snapshot| snapshot.member_count == 4)
}

fn on_moss(snapshots: &[GroupSnapshot]) -> bool {
    snapshots.iter().all(|snapshot| !snapshot.anonymous)
}

// The admin may take a departure and a joiner's KeyPackage in one turn,
// before it looked at the members again.
#[test]
fn a_contact_admitted_as_a_member_leaves_never_sits_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.hold_back(&joining.nets.direct, &[ALICE, BOB], DAVE, ROUTES);

    joining.close(CAROL);
    joining.join(DAVE);
    joining.settle(&[ALICE, BOB, DAVE], three_joined);

    assert!(
        !joining.found_carols_room(DAVE),
        "Dave sat in the room Carol still knows"
    );
}

// With nothing lost, the joiner learns the secret drawn after the departure
// and sits with the others.
#[test]
fn a_contact_admitted_as_a_member_leaves_sits_in_the_others_new_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.close(CAROL);
    joining.join(DAVE);
    joining.settle(&[ALICE, BOB, DAVE], three_joined);

    joining.settle(&[ALICE, BOB, DAVE], on_moss);

    let dave_room = joining.last_room(DAVE);
    assert_eq!(dave_room, joining.last_room(ALICE));
    assert_ne!(dave_room.as_ref(), Some(&joining.known));
}

// Dave's first look at the members comes after a commit that removed one,
// so the secret his Welcome carried is stale before he ever looks.
#[test]
fn a_newcomer_that_hears_of_a_removal_with_its_welcome_never_sits_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(false);
    joining.join(DAVE);
    joining.settle(&[ALICE, BOB], four_joined);
    joining.hold_back(&joining.nets.tor, &[ALICE, BOB], DAVE, ROUTES);
    joining.close(CAROL);
    joining.settle(&[ALICE, BOB], three_joined);

    joining.settle(&[DAVE], three_joined);

    assert!(
        !joining.found_carols_room(DAVE),
        "Dave sat in the room Carol still knows"
    );
}

// Bob is away while Dave joins with the room's secret in his Welcome and
// leaves again: both commits reach Bob in one step, so the members he sees
// on his next look are the ones he saw before.
#[test]
fn a_member_away_while_another_joined_and_left_does_not_stay_in_the_leavers_room() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.hold_back(&joining.nets.direct, &[ALICE, CAROL], BOB, ROUTES);
    joining.join(DAVE);
    joining.settle(&[ALICE, CAROL, DAVE], four_joined);
    joining.close(DAVE);
    joining.settle(&[ALICE, CAROL], three_joined);

    let bob = &mut joining.members[BOB];
    let snapshot = bob.runtime.poll(&joining.group.group_id).unwrap();

    assert_eq!(snapshot.member_count, 3);
    assert!(
        !joining
            .nets
            .direct
            .open_room_names(&bob.account)
            .contains(&joining.known),
        "Bob stayed in the room Dave still knows"
    );
}

// Dave's Welcome is lost, Carol leaves, and Dave asks again: the admission
// Alice replays must not hand him the secret Carol knows. He takes the
// Welcome, for an epoch Carol was still in, before he hears of her removal,
// and he is in the group.
fn replay_after_a_removal(saved_by_an_older_build: bool) {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut joining = Joining::new(true);
    joining.hold_back(&joining.nets.direct, &[ALICE], DAVE, WELCOME);
    joining.join(DAVE);
    joining.settle(&[ALICE, BOB], four_joined);
    joining.close(CAROL);
    joining.settle(&[ALICE, BOB], three_joined);
    joining.hold_back(&joining.nets.direct, &[ALICE], DAVE, b"");
    let group = joining.group.group_id.clone();
    if saved_by_an_older_build {
        let alice = joining.members[ALICE].runtime.groups.get_mut(&group);
        for saved in alice.unwrap().admission_replays.values_mut() {
            *saved = as_older_build(saved);
        }
    }

    // The wait before Dave asks again passes.
    let dave = &mut joining.members[DAVE].runtime;
    dave.groups.get_mut(&group).unwrap().join_retry = Default::default();
    joining.settle(&[ALICE, DAVE], |snapshots| snapshots[1].member_count > 0);

    assert!(
        !joining.found_carols_room(DAVE),
        "Dave sat in the room Carol still knows"
    );
}

/// The saved admission as a build that did not record the sealed room
/// stored it.
fn as_older_build<T: serde::Serialize + serde::de::DeserializeOwned>(saved: &T) -> T {
    let mut fields = serde_json::to_value(saved).unwrap();
    fields.as_object_mut().unwrap().remove("sealed_room");
    serde_json::from_value(fields).unwrap()
}

#[test]
fn a_replayed_welcome_never_carries_a_secret_retired_since() {
    replay_after_a_removal(false);
}

#[test]
fn a_replay_saved_by_an_older_build_never_carries_a_secret_retired_since() {
    replay_after_a_removal(true);
}
