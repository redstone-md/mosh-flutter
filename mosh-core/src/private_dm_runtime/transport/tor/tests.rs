use std::sync::Arc;

use ed25519_dalek::SigningKey;

use super::framing::{read_frame, write_frame};
use super::keys::{nickname, Keys};
use super::{Shared, TorDirs, TorDmTransport, TorPhase, TorStatus};
use crate::onion_address::OnionAddress;
use crate::private_dm_runtime::transport::DmTransport;
use crate::stream_transport::{frame_for_channel, MAX_FRAMED_BYTES};
use crate::test_temp_directory::TempDirectory;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn frames_cross_a_stream_in_order_and_end_cleanly() {
    let frames = block_on(async {
        let (mut near, mut far) = tokio::io::duplex(1024);
        write_frame(&mut near, b"one").await.unwrap();
        write_frame(&mut near, b"").await.unwrap();
        drop(near);
        let mut frames = Vec::new();
        while let Some(frame) = read_frame(&mut far).await.unwrap() {
            frames.push(frame);
        }
        frames
    });
    assert_eq!(frames, vec![b"one".to_vec(), Vec::new()]);
}

// An unauthenticated sender must not make us allocate what it claims.
#[test]
fn an_oversized_length_is_refused_before_reading_the_body() {
    let refused = block_on(async {
        let (mut near, mut far) = tokio::io::duplex(64);
        let claimed = (MAX_FRAMED_BYTES as u32 + 1).to_be_bytes();
        tokio::io::AsyncWriteExt::write_all(&mut near, &claimed)
            .await
            .unwrap();
        read_frame(&mut far).await
    });
    assert!(refused.is_err());
}

#[test]
fn only_session_frames_reach_the_inbox() {
    let shared = Shared::new();
    let session = frame_for_channel("mls-data/session-1", b"text").unwrap();
    let device = frame_for_channel(super::super::super::devices::DEVICE_CHANNEL, b"claim").unwrap();
    shared.file(&session);
    shared.file(&device);
    shared.file(b"not a frame");
    let inbox = std::mem::take(&mut *super::lock(&shared.inbox));
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].channel, "mls-data/session-1");
    assert_eq!(inbox[0].payload, b"text");
}

// A group with a stranger in it reaches each member over Tor, so its frames
// go where a group room's frames from Moss go, not to the DM sessions.
#[test]
fn a_group_frame_is_filed_with_the_room_frames() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    crate::inbox::drain_all();
    let shared = Shared::new();
    shared.file(&frame_for_channel("group-data/mesh-1", b"text").unwrap());
    assert!(super::lock(&shared.inbox).is_empty());
    let filed = crate::inbox::drain_all();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].channel, "group-data/mesh-1");
    assert_eq!(filed[0].payload, b"text");
}

// An org with a stranger in it gossips over Tor the same way.
#[test]
fn an_org_frame_is_filed_with_the_room_frames() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    crate::inbox::drain_all();
    let shared = Shared::new();
    shared.file(&frame_for_channel("org-control/mesh-1", b"hello").unwrap());
    assert!(super::lock(&shared.inbox).is_empty());
    let filed = crate::inbox::drain_all();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].channel, "org-control/mesh-1");
}

// Tor names no sending node, so a group's directed history goes to the
// history reader with no node claimed, not with the room frames.
#[test]
fn a_group_history_frame_reaches_the_history_reader_without_a_node() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    crate::inbox::drain_all();
    crate::conversation::recovery::transport::drain();
    let shared = Shared::new();
    shared.file(&frame_for_channel("group-history/group-1", b"signed").unwrap());
    assert!(crate::inbox::drain_all().is_empty());
    let held: Vec<_> = crate::conversation::recovery::transport::drain()
        .into_iter()
        .map(|packet| (packet.claimed_peer, packet.payload))
        .collect();
    assert_eq!(held, vec![(None, b"signed".to_vec())]);
}

// A reset retires the old address generation: its route is left, and the
// old .onion's keys go with it, so nothing can host that address again.
#[test]
fn a_retired_contact_route_takes_its_onion_keys_along() {
    let dir = TempDirectory::new("mosh-tor-contact-retire");
    let dirs = TorDirs::under(dir.path());
    let tor = TorDmTransport::with_launch(dirs.clone(), Arc::new(|_, _, _| {}));
    let routes = tor.contact_routes().unwrap();
    let (old, new) = ("contact-0000", "contact-1111");
    routes.host(old, &[1; 32], &[format!("{old}-req")]).unwrap();
    routes.host(new, &[2; 32], &[format!("{new}-req")]).unwrap();

    routes.leave(old, &[format!("{old}-req")]);

    let keys = Keys::open(&dirs).unwrap();
    assert_eq!(keys.onion_of(&nickname(old).unwrap()).unwrap(), None);
    let new_key = SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes();
    assert_eq!(
        keys.onion_of(&nickname(new).unwrap()).unwrap(),
        Some(OnionAddress::from_bytes(new_key))
    );
}

// The wake tunnel on a real loopback socket: a Bad Gateway, never a direct
// connection, while Tor runs without a circuit.
#[test]
fn a_wake_tunnel_without_a_tor_circuit_answers_bad_gateway() {
    use std::io::{Read as _, Write as _};
    let dir = TempDirectory::new("mosh-tor-tunnel");
    let runs_without_circuit: super::engine::Launch =
        Arc::new(|shared, _, _| shared.set_status(TorStatus::of(TorPhase::Running)));
    let tor = TorDmTransport::with_launch(TorDirs::under(dir.path()), runs_without_circuit);

    let port = tor.tunnel("wake.invalid".to_string(), 443).unwrap();
    let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .write_all(b"CONNECT wake.invalid:443 HTTP/1.1\r\n\r\n")
        .unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 502"), "{answer}");
}
