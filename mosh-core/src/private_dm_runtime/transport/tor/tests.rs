use super::framing::{read_frame, write_frame};
use super::Shared;
use crate::stream_transport::{frame_for_channel, MAX_FRAMED_BYTES};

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
