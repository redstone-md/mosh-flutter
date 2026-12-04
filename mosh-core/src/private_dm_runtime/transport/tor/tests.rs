use std::sync::Arc;

use ed25519_dalek::SigningKey;

use super::framing::{read_frame, write_frame};
use super::keys::{nickname, Keys};
use super::{Shared, TorDirs, TorDmTransport};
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
