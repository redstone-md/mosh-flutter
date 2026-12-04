//! The contact route's stream protocol on in-memory streams: what an
//! opener writes reaches the host, and an answer reaches only the opener
//! listening on its channel.
use std::sync::Arc;

use super::{routes, Shared};
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;

const ROOM: &str = "contact-0000";

fn channel(suffix: &str) -> String {
    format!("{ROOM}-{suffix}")
}

/// Polls `ready` while the stream tasks run.
async fn until<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    for _ in 0..10_000 {
        if let Some(value) = ready() {
            return value;
        }
        tokio::task::yield_now().await;
    }
    panic!("the stream tasks never got there");
}

/// An opener joined to the host's route over one in-memory stream.
fn opener(host: &Arc<Shared>, reply: &str) -> Arc<Shared> {
    let guest = Arc::new(Shared::new());
    let listens = vec![reply.to_string()];
    guest
        .routes
        .join(ROOM, OnionAddress::from_bytes([7; 32]), &listens);
    let (near, far) = tokio::io::duplex(64 * 1024);
    tokio::spawn(routes::serve_opener(
        Arc::downgrade(host),
        ROOM.to_string(),
        far,
    ));
    let carried = Arc::clone(&guest);
    tokio::spawn(async move { routes::carry(&carried, ROOM, listens, near).await });
    guest
}

fn texts(frames: Vec<MossReceivedMessage>) -> Vec<(String, Vec<u8>)> {
    frames
        .into_iter()
        .map(|frame| (frame.channel, frame.payload))
        .collect()
}

// Regression: the host dropped every frame on a contact route, because the
// stream framing took only DM session channels.
#[test]
fn a_request_reaches_the_host_and_each_answer_only_its_own_opener() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let host = Arc::new(Shared::new());
        host.routes.host(ROOM, &[channel("req")]);
        let first = opener(&host, &channel("reply-aa"));
        let second = opener(&host, &channel("reply-bb"));

        until(|| {
            first
                .routes
                .publish(ROOM, &channel("req"), b"hello")
                .then_some(())
        })
        .await;
        let asked = until(|| Some(host.routes.drain()).filter(|frames| !frames.is_empty())).await;
        assert_eq!(texts(asked), [(channel("req"), b"hello".to_vec())]);

        for (reply, text) in [("reply-aa", "to first"), ("reply-bb", "to second")] {
            until(|| {
                host.routes
                    .publish(ROOM, &channel(reply), text.as_bytes())
                    .then_some(())
            })
            .await;
        }
        for (guest, reply, text) in [
            (&first, "reply-aa", "to first"),
            (&second, "reply-bb", "to second"),
        ] {
            let heard =
                until(|| Some(guest.routes.drain()).filter(|frames| !frames.is_empty())).await;
            assert_eq!(texts(heard), [(channel(reply), text.as_bytes().to_vec())]);
        }
    });
}
