use super::*;
use crate::moss_ffi::{no_peers_next_test_publish, MOSS_TEST_LOCK};
use crate::private_group_runtime::test_store::open_test_store;
use crate::test_temp_directory::TempDirectory;

struct Fixture {
    _directory: TempDirectory,
    moss: Arc<MossFfiRuntime>,
    store: Arc<Persistence>,
    attachments: Arc<AttachmentStore>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        crate::moss_ffi::drain_received_messages();
        let directory = TempDirectory::new(name);
        let path = directory.path().join("history.redb");
        Self {
            moss: Arc::new(MossFfiRuntime::load_default().unwrap()),
            store: Arc::new(open_test_store(&path)),
            attachments: Arc::new(AttachmentStore::new(directory.path()).unwrap()),
            _directory: directory,
        }
    }

    /// A run of the app over the fixture's store. Something else of the app
    /// holds its node, so closing a room does not wait for the node to stop.
    fn run(&self) -> PrivateGroupRuntime {
        let shared = SharedMossNode::new(self.moss.clone());
        shared.acquire(0, None).unwrap();
        let attachments = self.attachments.clone();
        let store = Some(self.store.clone());
        let mut runtime = PrivateGroupRuntime::from_shared_node(shared, attachments, store);
        runtime.rehydrate();
        runtime
    }
}

fn create(runtime: &mut PrivateGroupRuntime) -> GroupCreated {
    let request = CreateGroupRequest {
        label: None,
        display_name: "Alice".into(),
        listen_port: 0,
        static_peer: None,
        org_pubkey: None,
    };
    runtime.create_group(request).unwrap()
}

/// A second member of `group`, held at the crypto layer.
fn member(runtime: &mut PrivateGroupRuntime, group: &GroupCreated) -> MlsSessionCrypto {
    let mut member = MlsSessionCrypto::new("bo").unwrap();
    let package = member.key_package_bytes().unwrap();
    let session = runtime.groups.get_mut(&group.group_id).unwrap();
    let added = session.crypto.add_members(&[package.as_slice()]).unwrap();
    member
        .join_welcome(&added.welcome_bytes, &added.tree_bytes)
        .unwrap();
    member
}

/// A two-member group this device has left, with the member who stays and
/// the signature key of the leaf that left.
fn left(runtime: &mut PrivateGroupRuntime) -> (GroupCreated, MlsSessionCrypto, String) {
    let group = create(runtime);
    let stays = member(runtime, &group);
    let leaf = hex::encode(runtime.group_signer_public(&group.group_id).unwrap());
    assert!(runtime.close(&group.group_id).unwrap().closed);
    (group, stays, leaf)
}

fn confirm(group: &GroupCreated, by: &MlsSessionCrypto, signer: &str) {
    super::super::durability_tests::confirm_departure(&group.group_id, &group.mesh_id, by, signer);
}

fn held(fixture: &Fixture) -> usize {
    fixture.store.list_group_departures().unwrap().len()
}

fn stored_record(group: &GroupCreated, signer: &str, left_at_ms: u64) -> Vec<u8> {
    let record = serde_json::json!({
        "group_id": group.group_id, "mesh_id": group.mesh_id, "listen_port": 0,
        "static_peer": null, "org_pubkey": null, "signer": signer, "members": [],
        "left_at_ms": left_at_ms, "notices": [[1]],
    });
    serde_json::to_vec(&record).unwrap()
}

#[test]
fn a_leave_is_held_until_a_member_of_the_group_confirms_the_removal() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure");
    let mut runtime = fixture.run();
    // Alone in a group, a leaver owes nobody a notice.
    let alone = create(&mut runtime);
    runtime.close(&alone.group_id).unwrap();
    assert_eq!(held(&fixture), 0);

    let (group, stays, leaf) = left(&mut runtime);
    // The group is gone for the user. Handing the notice to the room does
    // not end it: the peer that took it may not be the one who commits.
    assert!(runtime.list().unwrap().groups.is_empty());
    assert_eq!(held(&fixture), 1);

    // Nor does the word of someone who was not a member.
    confirm(&group, &MlsSessionCrypto::new("eve").unwrap(), &leaf);
    runtime.list().unwrap();
    assert_eq!(held(&fixture), 1);

    confirm(&group, &stays, &leaf);
    runtime.list().unwrap();
    assert_eq!(held(&fixture), 0);
}

#[test]
fn a_restart_resumes_held_leaves_ends_one_cut_short_and_drops_an_old_one() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure-restart");
    let mut runtime = fixture.run();
    // Left while the room had nobody to take the notice: still a leave.
    let nobody = no_peers_next_test_publish();
    let (resumed, _stays, leaf_of_resumed) = left(&mut runtime);
    drop(nobody);
    let store = &fixture.store;
    // A leave that stopped between storing its notice and dropping the group.
    let cut_short = create(&mut runtime);
    let leaf = hex::encode(runtime.group_signer_public(&cut_short.group_id).unwrap());
    let record = stored_record(&cut_short, &leaf, now_ms());
    store.put_group_departure("cut-short", &record).unwrap();
    // A leave nobody confirmed for longer than a notice is kept, itself cut
    // short: its group goes, and so does the notice.
    let month_ago = now_ms() - 31 * 24 * 60 * 60 * 1000;
    let old = create(&mut runtime);
    let leaf = hex::encode(runtime.group_signer_public(&old.group_id).unwrap());
    let record = stored_record(&old, &leaf, month_ago);
    store.put_group_departure("old", &record).unwrap();
    // A group rejoined while the leave of its earlier leaf is still held:
    // the stored group is signed by another leaf, so both stay.
    let rejoined = create(&mut runtime);
    let record = stored_record(&rejoined, "earlier-leaf", now_ms());
    store.put_group_departure("rejoined", &record).unwrap();
    drop(runtime);

    let mut restarted = fixture.run();
    let groups = restarted.list().unwrap().groups;
    let groups = groups.iter().map(|group| group.group_id.as_str());
    assert_eq!(groups.collect::<Vec<_>>(), [rejoined.group_id.as_str()]);
    let kept = store.list_group_departures().unwrap();
    let mut kept = kept.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>();
    kept.sort_unstable();
    let resumed = format!("{}/{leaf_of_resumed}", resumed.group_id);
    let mut expected = ["cut-short", "rejoined", resumed.as_str()];
    expected.sort_unstable();
    assert_eq!(kept, expected);
}

#[test]
fn a_rejoin_keeps_the_leave_of_the_old_leaf_beside_the_new_session() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure-rejoin");
    let mut runtime = fixture.run();
    let (group, stays, leaf) = left(&mut runtime);

    let rejoin = JoinGroupRequest {
        invite_uri: group.invite_uri.clone(),
        display_name: "Alice".into(),
        listen_port: 0,
        static_peer: None,
        org_pubkey: None,
    };
    runtime.join_group(rejoin).unwrap();
    assert_eq!(held(&fixture), 1, "the old leaf still has to be removed");

    // The confirmation ends the leave and leaves the room to the session.
    confirm(&group, &stays, &leaf);
    assert!(runtime.poll(&group.group_id).is_ok());
    assert_eq!(held(&fixture), 0);
    assert_eq!(runtime.list().unwrap().groups.len(), 1);
}
