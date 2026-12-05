//! The user's own linked devices count as trusted members everywhere
//! (MOSH-178): a group of them and trusted contacts stays on the direct
//! path, and one that leaves the roster is a stranger again.
use super::super::memory::MemoryNet;
use super::super::RoomMembers;
use super::*;

const ME: &str = "me";
const FRIEND: &str = "friend";
const LAPTOP: &str = "laptop";

struct Group {
    direct: Arc<MemoryNet>,
    routes: Arc<RoutedDmTransport>,
}

/// A group of us, a trusted friend and our laptop, opened before our
/// device roster is known.
fn group() -> Group {
    let direct = MemoryNet::new();
    let tor = MemoryNet::onion_net();
    let routes = RoutedDmTransport::new(
        direct.endpoint(ME),
        tor.endpoint(ME),
        AnonymitySettings::new(false),
    );
    let friend = Counterpart {
        accounts: vec![AccountId::new(FRIEND)],
        onion: None,
        trusted: true,
        ..Default::default()
    };
    routes.note_counterpart("chat-with-friend", &friend);
    routes
        .open_room("group", &["group-data".to_string()], 0, None)
        .unwrap();
    let member = |account: &str| super::super::RoomMember::new(AccountId::new(account), None);
    let members = RoomMembers {
        members: vec![member(FRIEND), member(LAPTOP)],
        complete: true,
        moss_room: Some("grouproom-test".to_string()),
    };
    routes.note_members("group", &members);
    Group { direct, routes }
}

fn on_moss(group: &Group) -> bool {
    group.direct.open_rooms(ME) > 0
}

#[test]
fn a_group_with_an_own_device_and_trusted_contacts_takes_the_direct_path() {
    let group = group();
    assert!(!on_moss(&group), "an unknown laptop is a stranger");

    group.routes.note_own_devices(&[AccountId::new(LAPTOP)]);
    assert!(on_moss(&group));
}

#[test]
fn a_device_that_leaves_the_roster_turns_the_group_anonymous_and_moves_the_node() {
    let group = group();
    group.routes.note_own_devices(&[AccountId::new(LAPTOP)]);
    let node = group.direct.node_of(ME);

    group.routes.note_own_devices(&[]);
    assert!(!on_moss(&group));
    assert_ne!(group.direct.node_of(ME), node, "the node moved");
}
