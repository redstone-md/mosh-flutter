//! The Moss FFI runtime against the real library: startup, the node
//! config and two local peers. Identity and directed packets have their
//! own files.
use super::*;

#[path = "identity_tests.rs"]
mod identity;
#[path = "onion_tests.rs"]
mod onion;
#[path = "packet_tests.rs"]
mod packets;

/// Restores `MOSH_DEBUG_RECORD_DIR` as it was when dropped.
struct RestoreDebugRecordDir(Option<std::ffi::OsString>);

impl Drop for RestoreDebugRecordDir {
    fn drop(&mut self) {
        match self.0.take() {
            Some(value) => std::env::set_var("MOSH_DEBUG_RECORD_DIR", value),
            None => std::env::remove_var("MOSH_DEBUG_RECORD_DIR"),
        }
    }
}

#[test]
fn absent_room_discovery_symbol_preserves_legacy_startup() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut runtime = MossFfiRuntime::load_default().unwrap();
    runtime.set_room_peer_discovery = None;
    let node = Arc::new(runtime)
        .init_node("legacy-discovery", &node_config(0, None))
        .unwrap();
    node.start().unwrap_or_else(|error| {
        panic!(
            "Moss startup failed: {error}; last error: {:?}",
            node.last_error()
        )
    });
    node.set_room_known_peers("legacy-discovery", &["ab".repeat(32)])
        .unwrap();
    node.set_room_known_peers("legacy-discovery", &[]).unwrap();
    drop(node);
}

#[test]
fn anonymous_rooms_are_unavailable_without_their_symbols_or_pinned_cores() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut legacy = MossFfiRuntime::load_default().unwrap();
    legacy.host_anonymous_room = None;
    legacy.join_anonymous_room = None;
    let node = Arc::new(legacy)
        .init_node("legacy-anonymous", &node_config(0, None))
        .unwrap();
    node.start().unwrap();
    assert!(!node.anonymous_rooms_supported());
    assert!(matches!(
        node.host_anonymous_room("contact-room", &[1; 32]),
        Err(MossFfiError::Symbol(_))
    ));
    assert!(matches!(
        node.join_anonymous_room("contact-room", &[2; 32]),
        Err(MossFfiError::Symbol(_))
    ));
    drop(node);
    let node = Arc::new(MossFfiRuntime::load_default().unwrap())
        .init_node("unpinned-anonymous", &node_config(0, None))
        .unwrap();
    node.start().unwrap();
    assert!(node.anonymous_rooms_supported());
    assert!(matches!(
        node.host_anonymous_room("contact-room", &[1; 32]),
        Err(MossFfiError::Operation {
            name: "host_anonymous_room",
            ..
        })
    ));
}

const TEST_MESH: &str = "mosh-runtime-smoke";
const TEST_CHANNEL: &str = "mls-control";
const TEST_PAYLOAD: &[u8] = b"mosh-runtime-payload";

#[cfg(target_os = "windows")]
const TEST_LIBRARY_NAME: &str = "moss.dll";
#[cfg(target_os = "macos")]
const TEST_LIBRARY_NAME: &str = "libmoss.dylib";
#[cfg(all(unix, not(target_os = "macos")))]
const TEST_LIBRARY_NAME: &str = "libmoss.so";

#[test]
#[ignore]
fn two_local_moss_peers_exchange_payload() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let library_path = build_test_moss_library();
    let runtime =
        Arc::new(MossFfiRuntime::load_from_path(&library_path).expect("Moss library should load"));

    drain_received_messages();
    let alice = runtime
        .init_node(TEST_MESH, &node_config(42030, None))
        .expect("alice node should init");
    alice.start().expect("alice should start");
    alice
        .set_message_callback()
        .expect("alice callback should register");
    alice
        .subscribe(TEST_CHANNEL)
        .expect("alice should subscribe");

    let bob = runtime
        .init_node(TEST_MESH, &node_config(42031, Some("127.0.0.1:42030")))
        .expect("bob node should init");
    bob.start().expect("bob should start");
    bob.subscribe(TEST_CHANNEL).expect("bob should subscribe");
    bob.connect("127.0.0.1:42030").expect("bob should connect");

    std::thread::sleep(Duration::from_millis(250));
    bob.publish(TEST_CHANNEL, TEST_PAYLOAD)
        .expect("bob should publish");

    let received = wait_for_payload(TEST_PAYLOAD).expect("alice should receive payload");
    assert_eq!(received.channel, TEST_CHANNEL);
}

/// Port 0 is probed here as the shared node does, never handed to Moss.
fn node_config(port: u16, static_peer: Option<&str>) -> String {
    let port = match port {
        0 => dual_protocol_port(),
        port => port,
    };
    let peers = match static_peer {
        Some(peer) => format!("[\"{peer}\"]"),
        None => "[]".to_string(),
    };

    format!(
        r#"{{"trackers":[],"listen_port":{port},"static_peers":{peers},"gossipsub":{{"heartbeat_ms":50}},"nat":{{"upnp_enabled":false,"natpmp_enabled":false,"pcp_enabled":false}}}}"#
    )
}

#[test]
fn node_config_debug_plane_is_env_gated() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = RestoreDebugRecordDir(std::env::var_os("MOSH_DEBUG_RECORD_DIR"));
    let config = MossNodeConfig {
        listen_port: 42424,
        static_peer: None,
        ..MossNodeConfig::default()
    };
    std::env::remove_var("MOSH_DEBUG_RECORD_DIR");
    let plain = node_config_json(&config);
    assert!(
        !plain.contains("debug"),
        "shipping config must not open the debug plane: {plain}"
    );

    let dir = std::env::temp_dir().join("mosh-debug-test");
    std::fs::create_dir_all(&dir).expect("temp dir exists");
    std::env::set_var("MOSH_DEBUG_RECORD_DIR", &dir);
    let debugged = node_config_json(&config);
    std::env::remove_var("MOSH_DEBUG_RECORD_DIR");
    assert!(
        debugged.contains(r#""debug":{"enabled":true"#),
        "env var must open the debug plane: {debugged}"
    );
    assert!(
        debugged.contains(".mossrec"),
        "debug plane must record to the requested dir: {debugged}"
    );
}

fn build_test_moss_library() -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output_dir = manifest_dir.join("target").join("moss-test");
    let output_path = output_dir.join(TEST_LIBRARY_NAME);
    // The Moss checkout lives at <repo>/moss, i.e. one level up from the
    // crate manifest dir (mosh-core). A previous extra `..` only resolved
    // by accident when a sibling moss/ checkout existed next to the repo.
    let moss_dir = manifest_dir.join("..").join("moss");

    std::fs::create_dir_all(&output_dir).expect("Moss test output dir should exist");
    let output = std::process::Command::new("go")
        .arg("build")
        .arg("-buildmode=c-shared")
        .arg("-o")
        .arg(&output_path)
        .arg("./cmd/moss-ffi")
        .current_dir(&moss_dir)
        .output()
        .expect("go build should start");

    if !output.status.success() {
        panic!(
            "Moss shared build failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    output_path
}
