//! Which path a group's frames take (MOSH-178, ADR 0059). Each member runs
//! the routed transport over two in-memory nets: `direct` stands in for
//! Moss with private addresses, `tor` for Tor, where a member is reached only
//! at the onion its claim names. Trust comes from the chats the route policy
//! was told about, as in the app. A group with a member the user does not
//! trust must never put its room, or this installation's node, on Moss. A
//! room is announced in only once joined on Moss, so a room kept off the
//! direct net is never announced in either.

use super::*;
use crate::moss_ffi::MOSS_TEST_LOCK;
use crate::private_dm_runtime::transport::memory::{onion_of, MemoryNet};
use crate::private_dm_runtime::{
    AnonymitySettings, Counterpart, DmTransport, PeerTransport, RoutedDmTransport,
};
use crate::test_temp_directory::TempDirectory;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Member {
    account: String,
    routes: Arc<RoutedDmTransport>,
    runtime: PrivateGroupRuntime,
    clock: Arc<Mutex<Instant>>,
    /// Holds the node, so its account stays the same for the whole test.
    _node: Arc<MossNode>,
    /// The member's own store, which also keeps its account key.
    store: Option<Arc<Persistence>>,
    shared: Arc<SharedMossNode>,
    files: TempDirectory,
}

impl Member {
    /// A new process on the same node, store and nets: the runtime comes
    /// back from what it stored.
    fn restart(&mut self) {
        let _keys = keyed(&self.store);
        let attachments = Arc::new(AttachmentStore::new(self.files.path()).unwrap());
        self.runtime = PrivateGroupRuntime::on_net(
            Arc::clone(&self.shared),
            self.routes.clone(),
            attachments,
            self.store.clone(),
        );
        self.runtime.rehydrate();
    }

    /// Lets `time` pass on this member's route policy.
    fn wait(&self, time: Duration) {
        *self.clock.lock().unwrap() += time;
    }

    /// The user trusts `other` with the direct path, or takes that back,
    /// the way its chat tells the route policy.
    fn trust(&self, other: &Member, trusted: bool) {
        let chat = format!("chat-{}", other.account);
        self.routes.note_counterpart(
            &chat,
            &Counterpart {
                accounts: vec![AccountId::new(other.account.as_str())],
                onion: Some(onion_of(&other.account)),
                trusted,
                ..Default::default()
            },
        );
    }
}

struct Nets {
    direct: Arc<MemoryNet>,
    tor: Arc<MemoryNet>,
    moss: Arc<MossFfiRuntime>,
    /// No stored account key: every member's node gets an account of its own.
    _keys: crate::account_key::RestoreKeystore,
}

impl Nets {
    fn new() -> Self {
        Self {
            direct: MemoryNet::private_addresses(),
            tor: MemoryNet::onion_net(),
            moss: Arc::new(MossFfiRuntime::load_default().unwrap()),
            _keys: crate::account_key::replace_test_keystore(None),
        }
    }

    /// A member without a store. As admin it keeps no commit log, so a
    /// member that missed a commit in the room cannot catch up from it.
    fn member(&self) -> Member {
        self.member_storing(false)
    }

    /// A member with a store of its own, as history recovery needs.
    fn stored_member(&self) -> Member {
        self.member_storing(true)
    }

    fn member_storing(&self, stored: bool) -> Member {
        let files = TempDirectory::new("mosh-anonymous-group");
        let store = stored.then(|| {
            Arc::new(super::test_store::open_test_store(
                &files.path().join("store.redb"),
            ))
        });
        let _keys = keyed(&store);
        let shared = SharedMossNode::new(Arc::clone(&self.moss));
        let node = shared.acquire(0, None).unwrap();
        let account = node.account().into_string();
        let clock = Arc::new(Mutex::new(Instant::now()));
        let now = Arc::clone(&clock);
        let routes = RoutedDmTransport::with_clock(
            self.direct.endpoint(&account),
            self.tor.endpoint(&account),
            AnonymitySettings::new(false),
            Arc::new(move || *now.lock().unwrap()),
        );
        let attachments = Arc::new(AttachmentStore::new(files.path()).unwrap());
        let runtime = PrivateGroupRuntime::on_net(
            Arc::clone(&shared),
            routes.clone(),
            attachments,
            store.clone(),
        );
        Member {
            account,
            routes,
            runtime,
            clock,
            _node: node,
            store,
            shared,
            files,
        }
    }

    fn link(&self, a: &Member, b: &Member) {
        self.direct
            .link_both(&a.account, &b.account, PeerTransport::Direct);
        self.tor
            .link_both(&a.account, &b.account, PeerTransport::Direct);
    }

    /// Both users trust each other, and each knows the other's node, the
    /// way their trusted chat would have told it.
    fn befriend(&self, a: &Member, b: &Member) {
        self.link(a, b);
        a.trust(b, true);
        b.trust(a, true);
        self.direct.introduce(&a.account, &b.account);
        self.direct.introduce(&b.account, &a.account);
    }
}

/// A stored member signs with the account key its store keeps.
fn keyed(store: &Option<Arc<Persistence>>) -> Option<crate::account_key::RestoreKeystore> {
    store
        .clone()
        .map(|store| crate::account_key::replace_test_keystore(Some(store)))
}

fn create(member: &mut Member) -> GroupCreated {
    let _keys = keyed(&member.store);
    member
        .runtime
        .create_group(CreateGroupRequest {
            label: None,
            display_name: "Alice".into(),
            listen_port: 0,
            static_peer: None,
            org_pubkey: None,
        })
        .unwrap()
}

fn join(member: &mut Member, invite: &str) {
    let _keys = keyed(&member.store);
    member
        .runtime
        .join_group(JoinGroupRequest {
            invite_uri: invite.to_string(),
            display_name: "Bob".into(),
            org_pubkey: None,
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
}

/// Polls every member in turn until `done` holds. Each poll moves frames one
/// hop, so a bounded number of turns is enough.
fn settle(members: &mut [&mut Member], group: &str, done: impl Fn(&[GroupSnapshot]) -> bool) {
    let mut counts = Vec::new();
    for _ in 0..20 {
        let snapshots: Vec<_> = members
            .iter_mut()
            .map(|member| member.runtime.poll(group).unwrap())
            .collect();
        if done(&snapshots) {
            return;
        }
        counts = snapshots.iter().map(|s| s.member_count).collect();
    }
    panic!("the group did not settle; member counts {counts:?}");
}

fn both_joined(snapshots: &[GroupSnapshot]) -> bool {
    snapshots.iter().all(|snapshot| snapshot.member_count == 2)
}

fn three_joined(snapshots: &[GroupSnapshot]) -> bool {
    snapshots.iter().all(|snapshot| snapshot.member_count == 3)
}

fn heard(text: &str) -> impl Fn(&[GroupSnapshot]) -> bool + '_ {
    move |snapshots| {
        snapshots
            .iter()
            .all(|snapshot| snapshot.messages.iter().any(|message| message.body == text))
    }
}

// Anyone can write an invitation that names a contact the joiner trusts;
// only the contact's own signature lets it stand for the group.
#[test]
fn a_forged_invite_naming_a_trusted_contact_keeps_the_joiner_off_moss() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (alice, mut bob, mut mallory) = (nets.member(), nets.member(), nets.member());
    nets.link(&bob, &mallory);
    nets.link(&bob, &alice);
    bob.trust(&alice, true);
    nets.direct.introduce(&bob.account, &alice.account);
    let group = create(&mut mallory);
    let forged = group
        .invite_uri
        .replace(&mallory.account, &alice.account)
        .replace(
            &onion_of(&mallory.account).to_string(),
            &onion_of(&alice.account).to_string(),
        );
    assert_ne!(forged, group.invite_uri);

    join(&mut bob, &forged);
    for _ in 0..3 {
        bob.runtime.poll(&group.group_id).unwrap();
    }

    assert!(nets.direct.rooms_opened(&bob.account).is_empty());
    assert_eq!(nets.direct.all_publish_attempts(&bob.account), 0);
    // Bob knows Alice's node, yet hands the KeyPackage only to an onion.
    assert_eq!(nets.direct.stream_attempts(&bob.account), 0);
}

#[test]
fn an_untrusted_joiner_never_reaches_moss_and_takes_the_group_off_it() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.link(&alice, &bob);
    let group = create(&mut alice);
    // Alone in the group, Alice has no stranger to hide from; after the
    // grace she listens on Tor for a joiner that hides from her.
    alice.wait(Duration::from_secs(31));
    alice.runtime.poll(&group.group_id).unwrap();
    let alice_node = nets.direct.node_of(&alice.account);
    let alice_published = nets.direct.all_publish_attempts(&alice.account);

    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    alice.runtime.send(&group.group_id, "hello".into()).unwrap();
    bob.runtime.send(&group.group_id, "hi".into()).unwrap();
    settle(&mut [&mut alice, &mut bob], &group.group_id, heard("hello"));
    settle(&mut [&mut alice, &mut bob], &group.group_id, heard("hi"));

    assert!(nets.direct.rooms_opened(&bob.account).is_empty());
    assert_eq!(nets.direct.all_publish_attempts(&bob.account), 0);
    assert_eq!(nets.direct.open_rooms(&alice.account), 0);
    assert_ne!(nets.direct.node_of(&alice.account), alice_node);
    assert_eq!(
        nets.direct.all_publish_attempts(&alice.account),
        alice_published
    );
}

#[test]
fn a_group_of_trusted_contacts_stays_on_moss() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.befriend(&alice, &bob);
    let group = create(&mut alice);
    let alice_node = nets.direct.node_of(&alice.account);

    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    alice.runtime.send(&group.group_id, "hello".into()).unwrap();
    settle(&mut [&mut alice, &mut bob], &group.group_id, heard("hello"));

    assert_eq!(nets.direct.open_rooms(&alice.account), 1);
    assert_eq!(
        nets.direct.rooms_opened(&alice.account),
        nets.direct.rooms_opened(&bob.account)
    );
    assert_eq!(nets.tor.stream_attempts(&alice.account), 0);
    assert_eq!(nets.tor.stream_attempts(&bob.account), 0);
    assert_eq!(nets.direct.node_of(&alice.account), alice_node);
    assert!(!alice.runtime.poll(&group.group_id).unwrap().anonymous);
}

#[test]
fn taking_trust_back_takes_the_group_off_moss_and_moves_the_node() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(), nets.member());
    nets.befriend(&alice, &bob);
    let group = create(&mut alice);
    join(&mut bob, &group.invite_uri);
    settle(&mut [&mut alice, &mut bob], &group.group_id, both_joined);
    let alice_node = nets.direct.node_of(&alice.account);

    alice.trust(&bob, false);
    alice.runtime.poll(&group.group_id).unwrap();
    // Bob still trusts Alice: his text finds nobody on Moss, so he brings
    // Tor up, where she reaches him from then on.
    bob.runtime
        .send(&group.group_id, "still there?".into())
        .unwrap();
    for _ in 0..2 {
        bob.runtime.poll(&group.group_id).unwrap();
        alice.runtime.poll(&group.group_id).unwrap();
    }
    alice
        .runtime
        .send(&group.group_id, "over tor".into())
        .unwrap();
    settle(
        &mut [&mut alice, &mut bob],
        &group.group_id,
        heard("over tor"),
    );
    let alice_published = nets.direct.all_publish_attempts(&alice.account);
    alice
        .runtime
        .send(&group.group_id, "and again".into())
        .unwrap();
    settle(
        &mut [&mut alice, &mut bob],
        &group.group_id,
        heard("and again"),
    );

    assert_eq!(nets.direct.open_rooms(&alice.account), 0);
    assert_ne!(nets.direct.node_of(&alice.account), alice_node);
    assert_eq!(
        nets.direct.all_publish_attempts(&alice.account),
        alice_published
    );
    assert!(alice.runtime.poll(&group.group_id).unwrap().anonymous);
}

#[path = "anonymity_tests/hidden_room.rs"]
mod hidden_room;

#[path = "anonymity_tests/catch_up.rs"]
mod catch_up;

#[path = "anonymity_tests/history.rs"]
mod history;

#[path = "anonymity_tests/mixed_trust.rs"]
mod mixed_trust;

#[path = "anonymity_tests/room_secret.rs"]
mod room_secret;

#[path = "anonymity_tests/late_removal.rs"]
mod late_removal;
