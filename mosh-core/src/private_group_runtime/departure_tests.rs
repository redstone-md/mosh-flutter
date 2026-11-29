use super::*;
use crate::moss_ffi::{no_peers_next_test_publish, MOSS_TEST_LOCK};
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
            store: Arc::new(Persistence::open_with_dek(&path, [85; 32]).unwrap()),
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

/// Create a group and leave it while its room has nobody to tell.
fn leave_unheard(runtime: &mut PrivateGroupRuntime) -> GroupCreated {
    let group = create(runtime);
    let _nobody = no_peers_next_test_publish();
    assert!(runtime.close(&group.group_id).unwrap().closed);
    group
}

#[test]
fn a_leave_nobody_heard_is_told_once_the_room_has_someone() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure");
    let mut runtime = fixture.run();
    leave_unheard(&mut runtime);

    // The group is gone for the user, while its notice is kept.
    assert_eq!(fixture.store.list_group_departures().unwrap().len(), 1);
    assert!(runtime.list().unwrap().groups.is_empty());
    // That turn handed the notice over.
    assert!(fixture.store.list_group_departures().unwrap().is_empty());
}

#[test]
fn a_restart_resumes_a_leave_nobody_heard_and_ends_one_cut_short() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure-restart");
    let mut runtime = fixture.run();
    let left = leave_unheard(&mut runtime);
    // A leave that stopped between storing its notice and dropping the group.
    let cut_short = create(&mut runtime);
    let notice = serde_json::json!({
        "group_id": cut_short.group_id, "mesh_id": cut_short.mesh_id,
        "listen_port": 0, "static_peer": null, "notices": [[1]],
    });
    let notice = serde_json::to_vec(&notice).unwrap();
    let store = &fixture.store;
    store
        .put_group_departure(&cut_short.group_id, &notice)
        .unwrap();
    drop(runtime);

    let mut restarted = fixture.run();
    let mut held = store.list_group_departures().unwrap();
    held.sort();
    let mut both = [left.group_id, cut_short.group_id];
    both.sort();
    assert_eq!(held.into_iter().map(|(id, _)| id).collect::<Vec<_>>(), both);
    // Neither group comes back, and that turn hands both notices over.
    assert!(restarted.list().unwrap().groups.is_empty());
    assert!(store.list_group_departures().unwrap().is_empty());
    assert!(store.list_groups().unwrap().is_empty());
}

#[test]
fn rejoining_a_group_ends_a_leave_nobody_heard() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let fixture = Fixture::new("mosh-group-departure-rejoin");
    let mut runtime = fixture.run();
    let group = leave_unheard(&mut runtime);

    runtime
        .join_group(JoinGroupRequest {
            invite_uri: group.invite_uri,
            display_name: "Alice".into(),
            listen_port: 0,
            static_peer: None,
            org_pubkey: None,
        })
        .unwrap();
    assert!(fixture.store.list_group_departures().unwrap().is_empty());
}
