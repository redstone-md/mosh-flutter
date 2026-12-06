//! Directed packets: refusals, missing symbols and the empty packet.
use super::*;

#[test]
fn directed_packets_surface_a_refused_target() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let node = runtime
        .init_node("directed-refusal", &node_config(0, None))
        .unwrap();
    assert!(matches!(
        node.send_to_peer("not-a-peer", b"sealed-media"),
        Err(MossFfiError::Operation {
            name: "send_to_peer",
            code: -11
        })
    ));
}

#[test]
fn directed_packet_capabilities_fail_explicitly_when_unavailable() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut runtime = MossFfiRuntime::load_default().unwrap();
    runtime.send_to_peer = None;
    runtime.set_packet_callback = None;
    let node = Arc::new(runtime)
        .init_node("missing-packets", &node_config(0, None))
        .unwrap();
    assert!(matches!(
        node.send_to_peer("peer", b"bytes"),
        Err(MossFfiError::Symbol(_))
    ));
    assert!(matches!(
        node.set_packet_callback(),
        Err(MossFfiError::Symbol(_))
    ));
}

#[test]
fn directed_packet_target_rejects_nul_before_crossing_ffi() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let node = runtime
        .init_node("invalid-packet-peer", &node_config(0, None))
        .unwrap();
    assert!(matches!(
        node.send_to_peer("peer\0suffix", b"bytes"),
        Err(MossFfiError::InvalidCString(_))
    ));
}

unsafe extern "C" fn deliver_empty_packet(
    _handle: MossHandle,
    callback: Option<PacketCallback>,
) -> i32 {
    // SAFETY: the native ABI permits a null buffer for a zero-length packet;
    // the 32-byte sender stays alive throughout this synchronous callback.
    unsafe { callback.unwrap()([0xAB; 32].as_ptr(), std::ptr::null(), 0) };
    MOSS_OK
}

#[test]
fn directed_callback_preserves_a_valid_empty_native_packet() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut runtime = MossFfiRuntime::load_default().unwrap();
    runtime.set_packet_callback = Some(deliver_empty_packet);
    let node = Arc::new(runtime)
        .init_node("empty-packet", &node_config(0, None))
        .unwrap();
    drain_received_messages();
    node.set_packet_callback().unwrap();
    let messages = drain_received_messages();
    assert_eq!(
        messages.len(),
        1,
        "a valid empty buffer is still a delivered packet"
    );
    assert!(messages[0].payload.is_empty());
}

// A group off Moss, or a joiner not in its room yet, is handed frames node
// to node; they go where the group's room frames go (ADR 0059).
#[test]
fn a_group_frame_from_another_node_is_filed_with_the_room_frames() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let frame =
        crate::stream_transport::frame_for_channel("group-control/group-1", b"welcome").unwrap();
    let peer = std::ffi::CString::new("ab".repeat(32)).unwrap();
    // SAFETY: both buffers outlive this synchronous callback.
    unsafe { on_stream_payload(peer.as_ptr(), frame.as_ptr(), frame.len() as u32) };
    let filed = drain_received_messages();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].channel, "group-control/group-1");
    assert_eq!(filed[0].payload, b"welcome");
}

// Over Moss a history frame must come from its signer's node, which a group
// frame does not name; only Tor files one on the history channel.
#[test]
fn a_history_frame_from_another_node_is_never_filed_with_the_room_frames() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let frame =
        crate::stream_transport::frame_for_channel("group-history/group-1", b"history").unwrap();
    let peer = std::ffi::CString::new("ab".repeat(32)).unwrap();
    // SAFETY: both buffers outlive this synchronous callback.
    unsafe { on_stream_payload(peer.as_ptr(), frame.as_ptr(), frame.len() as u32) };
    let filed = drain_received_messages();
    assert!(filed
        .iter()
        .all(|message| !message.channel.starts_with("group-history/")));
}
