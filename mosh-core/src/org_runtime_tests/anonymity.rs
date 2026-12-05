//! Orgs follow the group rule (MOSH-178, ADR 0059). Each member runs the
//! routed transport over two in-memory nets: `direct` stands in for Moss with
//! private addresses, `tor` for Tor, where a member is reached only at the
//! onion it is known by. An org with a member the user does not trust never
//! opens its room on Moss; a joiner reaches the door the bundle names.

use super::*;
use crate::private_dm_runtime::transport::memory::{onion_of, MemoryNet};
use crate::private_dm_runtime::{
    AnonymitySettings, Counterpart, DmTransport, PeerTransport, RoutedDmTransport,
};
use crate::test_temp_directory::TempDirectory;

const MESH: &str = "orgmesh-anonymous";

struct Member {
    account: AccountId,
    runtime: OrgRuntime,
    routes: Arc<RoutedDmTransport>,
    store: Arc<Persistence>,
    _files: TempDirectory,
}

impl Member {
    fn name(&self) -> &str {
        self.account.as_str()
    }

    fn join(&mut self, bundle: &str) {
        self.runtime
            .join_org(JoinOrgRequest {
                bundle_uri: bundle.to_string(),
                display_name: "member".into(),
                listen_port: 0,
                static_peer: None,
            })
            .unwrap();
    }

    fn poll(&mut self) -> OrgSnapshot {
        self.runtime.poll(&org_key_hex()).unwrap()
    }

    /// The member's runtime again from its store, as after a restart.
    fn restart(&mut self, nets: &Nets) {
        let shared = SharedMossNode::new(Arc::clone(&nets.moss));
        self.runtime = OrgRuntime::on_net(shared, self.routes.clone(), Some(self.store.clone()));
        self.runtime.rehydrate();
    }

    /// The user trusts `other` with the direct path, the way its chat tells
    /// the route policy.
    fn trust(&self, other: &Member) {
        self.routes.note_counterpart(
            &format!("chat-{}", other.name()),
            &Counterpart {
                accounts: vec![other.account.clone()],
                onion: Some(onion_of(other.name())),
                trusted: true,
                ..Default::default()
            },
        );
    }
}

struct Nets {
    direct: Arc<MemoryNet>,
    tor: Arc<MemoryNet>,
    moss: Arc<MossFfiRuntime>,
}

impl Nets {
    fn new() -> Self {
        drain_received_messages();
        Self {
            direct: MemoryNet::private_addresses(),
            tor: MemoryNet::onion_net(),
            moss: Arc::new(MossFfiRuntime::load_default().unwrap()),
        }
    }

    fn member(&self, seed: u8, always_anonymous: bool) -> Member {
        let files = TempDirectory::new("mosh-anonymous-org");
        let store = Arc::new(
            Persistence::open_with_dek(&files.path().join("store.redb"), [9u8; 32]).unwrap(),
        );
        store.put_account_key(&identity_blob([seed; 32])).unwrap();
        let account = AccountId::of_signer(&SigningKey::from_bytes(&[seed; 32]));
        let routes = RoutedDmTransport::new(
            self.direct.endpoint(account.as_str()),
            self.tor.endpoint(account.as_str()),
            AnonymitySettings::new(always_anonymous),
        );
        let shared = SharedMossNode::new(Arc::clone(&self.moss));
        let runtime = OrgRuntime::on_net(shared, routes.clone(), Some(store.clone()));
        Member {
            account,
            runtime,
            routes,
            store,
            _files: files,
        }
    }

    fn link(&self, a: &Member, b: &Member) {
        self.direct
            .link_both(a.name(), b.name(), PeerTransport::Direct);
        self.tor
            .link_both(a.name(), b.name(), PeerTransport::Direct);
    }

    fn befriend(&self, a: &Member, b: &Member) {
        self.link(a, b);
        a.trust(b);
        b.trust(a);
        self.direct.introduce(a.name(), b.name());
        self.direct.introduce(b.name(), a.name());
    }
}

/// A bundle whose door is `door`, signed by `key`.
fn bundle_with_door(door: &Member, key: &SigningKey) -> String {
    let door = OrgDoor {
        account: door.account.clone(),
        onion: onion_of(door.name()),
    };
    with_door(&org_bundle(MESH), &door, key).unwrap()
}

/// Alice answers at the door and holds the roster naming both.
fn alice_at_the_door(alice: &mut Member, bob: &Member, bundle: &str) {
    alice.join(bundle);
    let roster = signed_roster(
        1,
        &[
            (alice.name(), "alice", "admin"),
            (bob.name(), "bob", "member"),
        ],
    );
    alice
        .runtime
        .ingest_for_test(&org_key_hex(), &roster_wire(&roster));
}

/// Polls both until Bob holds the roster and Alice holds Bob's offer.
fn bob_offers_alice_a_group(alice: &mut Member, bob: &mut Member) -> bool {
    for _ in 0..10 {
        alice.poll();
        if bob.poll().in_roster {
            break;
        }
    }
    let org = org_key_hex();
    if bob
        .runtime
        .send_group_offer(&org, &alice.account, "mosh://group?mesh=g", None)
        .is_err()
    {
        return false;
    }
    (0..10).any(|_| {
        bob.poll();
        !alice.poll().group_offers.is_empty()
    })
}

#[test]
fn an_org_with_a_member_the_user_does_not_trust_never_reaches_moss() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(61, false), nets.member(62, false));
    nets.link(&alice, &bob);
    let bundle = bundle_with_door(&alice, &org_key());
    alice_at_the_door(&mut alice, &bob, &bundle);

    bob.join(&bundle);
    assert!(bob_offers_alice_a_group(&mut alice, &mut bob));

    for member in [&alice, &bob] {
        assert!(nets.direct.rooms_opened(member.name()).is_empty());
        assert_eq!(nets.direct.all_publish_attempts(member.name()), 0);
    }
    assert!(alice.poll().anonymous && bob.poll().anonymous);
}

// Anyone holding a leaked bundle can rewrite its door; only the org key's
// signature makes it one.
#[test]
fn a_door_the_org_key_did_not_sign_is_never_knocked_at() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(63, false), nets.member(64, false));
    nets.link(&alice, &bob);
    let forged = bundle_with_door(&alice, &SigningKey::from_bytes(&[99; 32]));
    let bundle = bundle_with_door(&alice, &org_key());
    alice_at_the_door(&mut alice, &bob, &bundle);

    bob.join(&forged);
    for _ in 0..5 {
        alice.poll();
        assert!(!bob.poll().in_roster);
    }

    assert_eq!(nets.tor.stream_attempts(bob.name()), 0);
    assert!(nets.direct.rooms_opened(bob.name()).is_empty());
}

// A bundle names the mesh, and bundles leak: the room on Moss is named after
// a secret only roster members hold.
#[test]
fn an_org_of_trusted_contacts_meets_on_moss_in_a_room_the_bundle_does_not_name() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(65, false), nets.member(66, false));
    nets.befriend(&alice, &bob);
    let bundle = bundle_with_door(&alice, &org_key());
    alice_at_the_door(&mut alice, &bob, &bundle);

    bob.join(&bundle);
    assert!(bob_offers_alice_a_group(&mut alice, &mut bob));

    let room = nets.direct.rooms_opened(alice.name());
    assert_eq!(room.len(), 1);
    assert_ne!(room[0], MESH);
    assert_eq!(nets.direct.rooms_opened(bob.name()), room);
    assert!(!alice.poll().anonymous && !bob.poll().anonymous);
}

// A member taken off the roster keeps the secret it knew, so those who stay
// move to a room named after a new one.
#[test]
fn a_member_off_the_roster_loses_the_org_s_room() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(69, false), nets.member(70, false));
    let mut carol = nets.member(71, false);
    for (a, b) in [(&alice, &bob), (&alice, &carol), (&bob, &carol)] {
        nets.befriend(a, b);
    }
    let bundle = bundle_with_door(&alice, &org_key());
    let all = [
        (alice.name(), "alice", "admin"),
        (bob.name(), "bob", "member"),
        (carol.name(), "carol", "member"),
    ];
    let v1 = roster_wire(&signed_roster(1, &all));
    let v2 = roster_wire(&signed_roster(2, &all[..2]));
    for member in [&mut alice, &mut bob, &mut carol] {
        member.join(&bundle);
        member.runtime.ingest_for_test(&org_key_hex(), &v1);
    }
    for _ in 0..5 {
        for member in [&mut alice, &mut bob, &mut carol] {
            member.poll();
        }
    }
    let first = nets.direct.rooms_opened(carol.name());
    assert_eq!(nets.direct.rooms_opened(bob.name()), first);

    for member in [&mut alice, &mut bob] {
        member.runtime.ingest_for_test(&org_key_hex(), &v2);
    }
    for _ in 0..5 {
        for member in [&mut alice, &mut bob, &mut carol] {
            member.poll();
        }
    }
    let now = nets.direct.rooms_opened(alice.name());
    assert_ne!(now.last(), first.last());
    assert_eq!(nets.direct.rooms_opened(bob.name()).last(), now.last());
    assert!(!nets
        .direct
        .rooms_opened(carol.name())
        .contains(now.last().unwrap()));
}

// Dave waits for his first secret and saw Carol leave. Alice has not seen
// that yet and hands him the secret she drew before: Carol still holds it,
// so Dave never meets anyone in its room (ADR 0059).
#[test]
fn a_member_never_takes_a_secret_drawn_before_a_removal_it_saw() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut dave) = (nets.member(72, false), nets.member(73, false));
    let carol = nets.member(74, false);
    for (a, b) in [(&alice, &dave), (&alice, &carol), (&dave, &carol)] {
        nets.befriend(a, b);
    }
    let bundle = bundle_with_door(&alice, &org_key());
    let all = [
        (alice.name(), "alice", "admin"),
        (carol.name(), "carol", "member"),
        (dave.name(), "dave", "member"),
    ];
    let v1 = roster_wire(&signed_roster(1, &all));
    let v2 = roster_wire(&signed_roster(2, &[all[0], all[2]]));
    for member in [&mut alice, &mut dave] {
        member.join(&bundle);
        member.runtime.ingest_for_test(&org_key_hex(), &v1);
    }
    dave.poll();
    // Alice's secret reaches Dave in the same step as the roster without
    // Carol, before any turn of his.
    alice.poll();
    dave.runtime.ingest_for_test(&org_key_hex(), &v2);

    for _ in 0..5 {
        dave.poll();
        alice.poll();
    }
    let before_removal = nets.direct.rooms_opened(alice.name());
    let before_removal = before_removal.first().expect("Alice meets on Moss");
    assert!(!nets
        .direct
        .rooms_opened(dave.name())
        .contains(before_removal));
}

// Dave saw Carol leave, then restarted. Alice has not seen the removal and
// hands him the secret she drew before it: Carol still holds it, so Dave
// never meets anyone in its room, restart or not (ADR 0059).
#[test]
fn a_restarted_member_still_refuses_a_secret_drawn_before_a_removal_it_saw() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut dave) = (nets.member(75, false), nets.member(76, false));
    let carol = nets.member(77, false);
    for (a, b) in [(&alice, &dave), (&alice, &carol), (&dave, &carol)] {
        nets.befriend(a, b);
    }
    let bundle = bundle_with_door(&alice, &org_key());
    let all = [
        (alice.name(), "alice", "admin"),
        (carol.name(), "carol", "member"),
        (dave.name(), "dave", "member"),
    ];
    let v1 = roster_wire(&signed_roster(1, &all));
    let v2 = roster_wire(&signed_roster(2, &[all[0], all[2]]));
    for member in [&mut alice, &mut dave] {
        member.join(&bundle);
        member.runtime.ingest_for_test(&org_key_hex(), &v1);
    }
    dave.runtime.ingest_for_test(&org_key_hex(), &v2);
    dave.restart(&nets);

    for _ in 0..5 {
        alice.poll();
        dave.poll();
    }
    let before_removal = nets.direct.rooms_opened(alice.name());
    let before_removal = before_removal.first().expect("Alice meets on Moss");
    assert!(!nets
        .direct
        .rooms_opened(dave.name())
        .contains(before_removal));
}

// Dave joins after Carol left: the first roster he sees already lacks her.
// Alice has not seen that yet and hands him the secret she drew before:
// Carol still holds it, so Dave never meets anyone in its room (ADR 0059).
#[test]
fn a_joiner_past_a_removal_refuses_a_secret_drawn_before_it() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut dave) = (nets.member(78, false), nets.member(79, false));
    let carol = nets.member(80, false);
    for (a, b) in [(&alice, &dave), (&alice, &carol), (&dave, &carol)] {
        nets.befriend(a, b);
    }
    let bundle = bundle_with_door(&alice, &org_key());
    let all = [
        (alice.name(), "alice", "admin"),
        (carol.name(), "carol", "member"),
        (dave.name(), "dave", "member"),
    ];
    let v1 = roster_wire(&signed_roster(1, &all));
    let v2 = roster_wire(&signed_roster(2, &[all[0], all[2]]));
    alice.join(&bundle);
    alice.runtime.ingest_for_test(&org_key_hex(), &v1);
    dave.join(&bundle);
    dave.runtime.ingest_for_test(&org_key_hex(), &v2);

    for _ in 0..5 {
        alice.poll();
        dave.poll();
    }
    let before_removal = nets.direct.rooms_opened(alice.name());
    let before_removal = before_removal.first().expect("Alice meets on Moss");
    assert!(!nets
        .direct
        .rooms_opened(dave.name())
        .contains(before_removal));
}

// "Always anonymous" keeps even an org of trusted contacts off Moss.
#[test]
fn always_anonymous_keeps_an_org_of_trusted_contacts_off_moss() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let nets = Nets::new();
    let (mut alice, mut bob) = (nets.member(67, true), nets.member(68, true));
    nets.befriend(&alice, &bob);
    let bundle = bundle_with_door(&alice, &org_key());
    alice_at_the_door(&mut alice, &bob, &bundle);

    bob.join(&bundle);
    assert!(bob_offers_alice_a_group(&mut alice, &mut bob));

    for member in [&alice, &bob] {
        assert!(nets.direct.rooms_opened(member.name()).is_empty());
    }
}
