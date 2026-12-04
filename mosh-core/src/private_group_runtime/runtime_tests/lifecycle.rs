use super::*;

#[test]
fn channel_group_id_strips_prefix() {
    assert_eq!(channel_group_id("group-control/g-1"), Some("g-1"));
    assert_eq!(channel_group_id("group-data/g-1"), Some("g-1"));
    assert_eq!(channel_group_id("public-channel/x"), None);
}

// Every group now shares one moss node, so a group's own room is what
// separates it from the others — and the node outliving the group is a new
// failure mode: nothing ends its subscriptions unless close says so.
#[test]
fn groups_share_one_node_and_close_releases_it() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let moss = Arc::new(MossFfiRuntime::load_default().expect("moss should load"));
    let mut runtime = PrivateGroupRuntime::from_shared(moss, temp_store(), None);
    let first = runtime
        .create_group(CreateGroupRequest {
            label: Some("First".to_string()),
            display_name: "Alice".to_string(),
            listen_port: 42370,
            static_peer: None,
            org_pubkey: None,
        })
        .expect("first group should be created");
    let second = runtime
        .create_group(CreateGroupRequest {
            label: Some("Second".to_string()),
            display_name: "Alice".to_string(),
            listen_port: 42371,
            static_peer: None,
            org_pubkey: None,
        })
        .expect("second group should be created");

    // One node, not two. Two would present the same peer id from two ports
    // and a remote peer would keep only the first.
    let first_node = Arc::as_ptr(
        &runtime
            .groups
            .get(&first.group_id)
            .expect("first group")
            .node,
    );
    let second_node = Arc::as_ptr(
        &runtime
            .groups
            .get(&second.group_id)
            .expect("second group")
            .node,
    );
    assert_eq!(
        first_node, second_node,
        "two open groups started two moss nodes under one identity"
    );
    assert_ne!(
        first.mesh_id, second.mesh_id,
        "groups must stay in separate rooms on the shared node"
    );

    runtime.close(&first.group_id).expect("first should close");
    assert!(
        runtime.shared_node.current().is_some(),
        "the shared node went down while a group was still open"
    );
    runtime
        .close(&second.group_id)
        .expect("second should close");
    assert!(
        runtime.shared_node.current().is_none(),
        "the shared node outlived every group — nothing would ever stop moss"
    );
}

// A group member speaks as the account, never as the node (ADR 0059): a
// create goes through while the node's network id cannot be read.
#[test]
fn a_group_is_created_under_the_account_not_the_node() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let moss = Arc::new(MossFfiRuntime::load_default().expect("moss should load"));
    let mut runtime = PrivateGroupRuntime::from_shared(moss, temp_store(), None);

    let _keyless = crate::moss_ffi::public_key_unavailable_next_node();
    runtime
        .create_group(CreateGroupRequest {
            label: Some("Account".to_string()),
            display_name: "Alice".to_string(),
            listen_port: 42390,
            static_peer: None,
            org_pubkey: None,
        })
        .expect("the account backs the group");
    assert!(runtime.shared_node.current().is_some());
}
