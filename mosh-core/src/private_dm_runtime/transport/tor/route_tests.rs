//! The contact route's stream protocol on in-memory streams: what an
//! opener writes reaches the host, and an answer reaches only the opener
//! listening on its channel.
use std::sync::Arc;

use tokio::io::AsyncWriteExt as _;

use super::framing::read_frame;
use super::{routes, Shared};
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
use crate::stream_transport::frame_for_channel;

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

/// A guest joined to the route and listening on `reply`, carrying its
/// frames over `stream`.
fn carried_guest(reply: &str, stream: tokio::io::DuplexStream) -> Arc<Shared> {
    let guest = Arc::new(Shared::new());
    let listens = vec![reply.to_string()];
    guest
        .routes
        .join(ROOM, &[OnionAddress::from_bytes([7; 32])], &listens);
    let carried = Arc::clone(&guest);
    tokio::spawn(async move {
        routes::carry(
            &carried,
            ROOM,
            OnionAddress::from_bytes([7; 32]),
            listens,
            stream,
        )
        .await
    });
    guest
}

/// An opener joined to the host's route over one in-memory stream.
fn opener(host: &Arc<Shared>, reply: &str) -> Arc<Shared> {
    let (near, far) = tokio::io::duplex(64 * 1024);
    tokio::spawn(routes::serve_opener(
        Arc::downgrade(host),
        ROOM.to_string(),
        far,
    ));
    carried_guest(reply, near)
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

// Regression: Tor delivers an answer in cells, and a frame the opener sent
// between two cells of it dropped the half already read, so every later
// answer on the stream was garbage.
#[test]
fn an_answer_split_around_an_opener_frame_still_arrives_whole() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (near, mut host) = tokio::io::duplex(64 * 1024);
        let guest = carried_guest(&channel("reply-aa"), near);
        read_frame(&mut host)
            .await
            .unwrap()
            .expect("the listen frame");

        let answer = frame_for_channel(&channel("reply-aa"), b"accepted").unwrap();
        let mut wire = (answer.len() as u32).to_be_bytes().to_vec();
        wire.extend(answer);
        host.write_all(&wire[..6]).await.unwrap();
        // The opener reads the first cell before it has anything to send.
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        until(|| {
            guest
                .routes
                .publish(ROOM, &channel("req"), b"text")
                .then_some(())
        })
        .await;
        read_frame(&mut host)
            .await
            .unwrap()
            .expect("the opener's frame");
        host.write_all(&wire[6..]).await.unwrap();

        let heard = until(|| Some(guest.routes.drain()).filter(|frames| !frames.is_empty())).await;
        assert_eq!(texts(heard), [(channel("reply-aa"), b"accepted".to_vec())]);
    });
}

// The address is public: a stranger who opens stream after stream cannot
// make the owner hold all of them. A stream past the limit is closed.
#[test]
fn streams_past_the_limit_are_turned_away() {
    use futures::FutureExt as _;
    use futures::StreamExt as _;
    use tokio::io::AsyncReadExt as _;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let host = Arc::new(Shared::new());
        host.routes.host(ROOM, &[channel("req")]);
        let (mut nears, fars): (Vec<_>, Vec<_>) = (0..=routes::OPENERS_MAX)
            .map(|_| tokio::io::duplex(1024))
            .unzip();
        let incoming = futures::stream::iter(fars)
            .map(|far| Box::new(far) as super::network::Connection)
            .boxed();
        tokio::spawn(routes::accept(
            Arc::downgrade(&host),
            ROOM.to_string(),
            incoming,
        ));

        let mut byte = [0u8; 1];
        let mut last = nears.pop().unwrap();
        let closed = until(|| last.read(&mut byte).now_or_never()).await;
        assert_eq!(closed.unwrap(), 0, "the stream past the limit is closed");
        assert!(
            nears[0].read(&mut byte).now_or_never().is_none(),
            "a stream within the limit stays open"
        );
    });
}
