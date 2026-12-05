use super::*;
use crate::private_group_runtime::test_store::open_test_store;

#[test]
fn normalize_strips_prefix_and_lowercases() {
    assert_eq!(normalize_name("@MOSH-DEV").unwrap(), "mosh-dev");
    assert_eq!(normalize_name("#general_chat").unwrap(), "general_chat");
    assert_eq!(normalize_name("  spaced  ").unwrap(), "spaced");
}

#[test]
fn normalize_rejects_invalid_input() {
    assert!(normalize_name("").is_err());
    assert!(normalize_name("with spaces").is_err());
    assert!(normalize_name("emoji😀").is_err());
    assert!(normalize_name(&"a".repeat(MAX_NAME_LEN + 1)).is_err());
}

#[test]
fn channel_name_strips_topic_prefix() {
    assert_eq!(
        channel_name_from_topic("public-channel/mosh-dev"),
        Some("mosh-dev")
    );
    assert_eq!(channel_name_from_topic("mls-control/sid"), None);
}

// Every joined channel now shares one moss node, so a channel's own room is
// what separates it from the others — and the node outliving the channel is
// a new failure mode: nothing ends its subscriptions unless leave says so.
#[test]
fn channels_share_one_node_and_leave_releases_it() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let runtime = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
    let mut channels = ChannelRuntime::from_shared(runtime, temp_store(), None);
    for (name, port) in [("shared-one", 42360u16), ("shared-two", 42361)] {
        channels
            .join(JoinChannelRequest {
                name: name.to_string(),
                display_name: "Alice".to_string(),
                listen_port: port,
                static_peer: None,
            })
            .unwrap_or_else(|error| panic!("{name} should join: {error}"));
    }

    // One node, not two. Two would present the same peer id from two ports
    // and a remote peer would keep only the first.
    let one = channels.channels.get("shared-one").expect("first channel");
    let two = channels.channels.get("shared-two").expect("second channel");
    assert_eq!(
        Arc::as_ptr(&one.node),
        Arc::as_ptr(&two.node),
        "two joined channels started two moss nodes under one identity"
    );
    assert_ne!(
        one.mesh_id, two.mesh_id,
        "channels must stay in separate rooms on the shared node"
    );

    channels.leave("shared-one").expect("first should leave");
    assert!(
        channels.shared_node.current().is_some(),
        "the shared node went down while a channel was still joined"
    );
    channels.leave("shared-two").expect("second should leave");
    assert!(
        channels.shared_node.current().is_none(),
        "the shared node outlived every channel — nothing would ever stop moss"
    );
}

#[test]
fn channel_history_survives_restart_without_duplicate_tail() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let mut db_path: PathBuf = std::env::temp_dir();
    db_path.push(format!(
        "mosh-channel-rehydrate-{}.redb",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&db_path);

    let persistence = Arc::new(open_test_store(&db_path));
    let runtime = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));

    {
        let mut channels = ChannelRuntime::from_shared(
            Arc::clone(&runtime),
            temp_store(),
            Some(persistence.clone()),
        );
        channels
            .join(JoinChannelRequest {
                name: "restart-channel".to_string(),
                display_name: "Alice".to_string(),
                listen_port: 42340,
                static_peer: None,
            })
            .expect("channel should join");
        channels
            .send("restart-channel", "hello after channel restart".to_string())
            .expect("channel message should send");
    }

    let mut revived = ChannelRuntime::from_shared(
        Arc::clone(&runtime),
        temp_store(),
        Some(persistence.clone()),
    );
    revived.rehydrate();

    let listing = revived.list().expect("listing should pass");
    let channel = listing
        .channels
        .iter()
        .find(|channel| channel.name == "restart-channel")
        .expect("rehydrated channel should be present");
    assert!(
        channel
            .messages
            .iter()
            .any(|message| message.body == "hello after channel restart"),
        "rehydrated channel message missing: {:?}",
        channel.messages
    );

    let listing2 = revived.list().expect("second listing should pass");
    let channel2 = listing2
        .channels
        .iter()
        .find(|channel| channel.name == "restart-channel")
        .expect("channel should still be present");
    let matching = channel2
        .messages
        .iter()
        .filter(|message| message.body == "hello after channel restart")
        .count();
    assert_eq!(matching, 1, "persist tail duplicated the channel message");

    let _ = std::fs::remove_file(&db_path);
}

// A channel speaks under a key of its own, never as the account or the node
// (ADR 0059): a member holding the account id cannot pick the user out.
#[test]
fn a_channel_speaks_under_its_own_key_not_the_account_or_the_node() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let runtime = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
    let mut channels = ChannelRuntime::from_shared(runtime, temp_store(), None);

    let snapshot = channels
        .join(JoinChannelRequest {
            name: "account-channel".to_string(),
            display_name: "Alice".to_string(),
            listen_port: 42346,
            static_peer: None,
        })
        .expect("the account backs the channel");
    let node = channels
        .shared_node
        .current()
        .expect("the join holds the node");
    assert_ne!(snapshot.device_fingerprint, node.account().as_str());
    let network_id = node
        .public_key_hex()
        .expect("a running node has a network id");
    assert_ne!(network_id, snapshot.device_fingerprint);
}

// One malformed frame in the inbox must not abort the drain: every valid
// frame queued behind it would be discarded from that drain (and the caller
// — send/poll/list all drain first — fails too). The DM and group runtimes
// pin the same shape; this closes the gap for public channels.
#[test]
fn a_malformed_frame_does_not_discard_the_valid_frames_behind_it() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let runtime = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
    let mut channels = ChannelRuntime::from_shared(runtime, temp_store(), None);
    channels
        .join(JoinChannelRequest {
            name: "drain-channel".to_string(),
            display_name: "Alice".to_string(),
            listen_port: 42347,
            static_peer: None,
        })
        .expect("channel should join");

    let peer_message = |body: &str| MossReceivedMessage {
        channel: "public-channel/drain-channel".to_string(),
        payload: serde_json::to_vec(&ChannelMessage {
            metadata: None,
            from_device: "Peer".to_string(),
            from_fingerprint: "peer-fingerprint".to_string(),
            body: body.to_string(),
            message_id: None,
            sent_at_ms: None,
            attachment: None,
            delivery_status: None,
            delivery_error: None,
            retryable: None,
            retry_count: None,
        })
        .expect("peer message should serialize"),
    };

    // The inbox is process-global and every moss callback files into it, so
    // the test injects straight through the same door: malformed first, the
    // valid frame behind it.
    let malformed = MossReceivedMessage {
        channel: "public-channel/drain-channel".to_string(),
        payload: b"not-json".to_vec(),
    };
    // A text no honest client could send is malformed too.
    let oversized = peer_message(&"x".repeat(crate::conversation::MAX_TEXT_CHARS + 1));
    let valid = peer_message("lands after the malformed frame");
    crate::inbox::deliver(malformed);
    crate::inbox::deliver(oversized);
    crate::inbox::deliver(valid);

    channels
        .drain_inbound()
        .expect("a malformed frame must not fail the drain");
    let snapshot = channels.poll("drain-channel").expect("poll should pass");
    let bodies: Vec<_> = snapshot.messages.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, ["lands after the malformed frame"]);
}

// Anyone can be in a public channel, so "always anonymous" keeps its room off
// Moss: none of its members sees the node (ADR 0059).
#[test]
fn always_anonymous_keeps_a_channel_room_off_moss() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();
    let runtime = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
    let mut channels = ChannelRuntime::from_shared(runtime, temp_store(), None);
    channels.follow_anonymity(true);
    channels
        .join(JoinChannelRequest {
            name: "hidden".to_string(),
            display_name: "Alice".to_string(),
            listen_port: 0,
            static_peer: None,
        })
        .expect("a channel joins while anonymous");
    let (node, mesh) = {
        let session = channels.channels.get("hidden").expect("joined channel");
        (Arc::clone(&session.node), session.mesh_id.clone())
    };
    assert!(!node.in_room(&mesh));
    assert!(channels.poll("hidden").unwrap().anonymous);

    channels.follow_anonymity(false);
    assert!(node.in_room(&mesh));
    assert!(!channels.poll("hidden").unwrap().anonymous);
    channels.follow_anonymity(true);
    assert!(!node.in_room(&mesh));
}
