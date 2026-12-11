//! An opener's stream to a contact route or a DM peer, through the
//! transport's own dialer over an in-memory network: one stream per joined
//! route or asked peer, and a new one once the owner restarted and its
//! stream died, or a connect never answered.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use tokio::task::AbortHandle;
use tor_hsservice::HsNickname;

use super::framing::read_frame;
use super::network::{Connection, Hosted, Network};
use super::{lock, Counterpart, DmTransport as _, TorDirs, TorDmTransport};
use crate::account_id::AccountId;
use crate::stream_transport::framed_message;
use crate::test_temp_directory::TempDirectory;

const ROOM: &str = "contact-0000";
/// Far above the in-memory dial and the 2 s redial backoff.
const PATIENCE: Duration = Duration::from_secs(10);

fn channel(suffix: &str) -> String {
    format!("{ROOM}-{suffix}")
}

/// A frame that reached the owner, with the stream it came on.
type Arrival = (usize, Vec<u8>);

/// The owner's .onion in memory. Each dial opens a stream the owner reads,
/// and a restart cuts every open stream, as the owner's process dying does.
struct MemoryOwner {
    arrivals: Mutex<mpsc::Sender<Arrival>>,
    streams: Mutex<Vec<AbortHandle>>,
    dials: AtomicUsize,
    /// How many of the first connects never answer, as arti's sometimes
    /// stay pending for minutes.
    hung: AtomicUsize,
}

impl MemoryOwner {
    fn new() -> (Arc<Self>, mpsc::Receiver<Arrival>) {
        let (arrivals, received) = mpsc::channel();
        let owner = Arc::new(Self {
            arrivals: Mutex::new(arrivals),
            streams: Mutex::new(Vec::new()),
            dials: AtomicUsize::new(0),
            hung: AtomicUsize::new(0),
        });
        (owner, received)
    }

    fn restart(&self) {
        for stream in lock(&self.streams).drain(..) {
            stream.abort();
        }
    }

    fn dials(&self) -> usize {
        self.dials.load(Ordering::SeqCst)
    }

    /// An opener whose Tor runs on this in-memory network.
    fn opener(self: &Arc<Self>, dir: &TempDirectory) -> Arc<TorDmTransport> {
        let network = Arc::clone(self);
        TorDmTransport::with_launch(
            TorDirs::under(dir.path()),
            Arc::new(move |shared, _, _| {
                *lock(&shared.network) = Some(network.clone());
            }),
        )
    }
}

impl Network for MemoryOwner {
    fn connect(&self, _host: String, _port: u16) -> BoxFuture<'static, Result<Connection, String>> {
        let stream = self.dials.fetch_add(1, Ordering::SeqCst) + 1;
        if stream <= self.hung.load(Ordering::SeqCst) {
            return Box::pin(futures::future::pending());
        }
        let (near, mut far) = tokio::io::duplex(64 * 1024);
        let arrivals = lock(&self.arrivals).clone();
        let reader = tokio::spawn(async move {
            while let Ok(Some(frame)) = read_frame(&mut far).await {
                if arrivals.send((stream, frame)).is_err() {
                    return;
                }
            }
        });
        lock(&self.streams).push(reader.abort_handle());
        Box::pin(async move { Ok(Box::new(near) as Connection) })
    }

    fn host(&self, _name: &HsNickname) -> Result<Hosted, String> {
        Err("the opener hosts nothing here".into())
    }
}

/// Publishes `body` on the route's request channel until it reaches the
/// owner, and returns the stream it came on. A frame handed to a stream
/// that dies is lost, as on Tor, and the next attempt carries it again.
fn deliver(tor: &TorDmTransport, arrivals: &mpsc::Receiver<Arrival>, body: &[u8]) -> usize {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let published = tor.publish(ROOM, &channel("req"), body).is_ok();
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "{body:?} never reached the owner");
        // Waits for the frame, or for other traffic: a new stream starts
        // with its listen frame, and is then worth another publish.
        let wait = if published {
            remaining
        } else {
            remaining.min(Duration::from_millis(100))
        };
        if let Ok((stream, frame)) = arrivals.recv_timeout(wait) {
            if framed_message(&frame).is_some_and(|message| message.payload == body) {
                return stream;
            }
        }
    }
}

fn joined(tor: &TorDmTransport) {
    tor.contact_routes()
        .unwrap()
        .join(ROOM, &[[7; 32]], &[channel("reply-aa")])
        .unwrap();
}

// Regression: a join that started Tor dialled the route twice, and the two
// streams knocked each other out every 2 s, so a text after the owner's
// restart never got through on the live network.
#[test]
fn an_opener_keeps_one_stream_and_redials_the_owner_after_its_restart() {
    let dir = TempDirectory::new("mosh-tor-redial");
    let (owner, arrivals) = MemoryOwner::new();
    let tor = owner.opener(&dir);
    joined(&tor);

    let before = deliver(&tor, &arrivals, b"before the restart");
    owner.restart();
    let after = deliver(&tor, &arrivals, b"after the restart");

    assert_ne!(before, after, "a new stream reached the restarted owner");
    assert_eq!(owner.dials(), 2, "one stream at a time");
}

#[test]
fn joining_a_route_again_replaces_its_stream() {
    let dir = TempDirectory::new("mosh-tor-rejoin");
    let (owner, arrivals) = MemoryOwner::new();
    let tor = owner.opener(&dir);
    joined(&tor);
    deliver(&tor, &arrivals, b"first join");

    tor.contact_routes()
        .unwrap()
        .leave(ROOM, &[channel("reply-aa")]);
    joined(&tor);
    deliver(&tor, &arrivals, b"second join");

    assert_eq!(owner.dials(), 2, "the left route's stream is gone");
}

// Each owner installation hosts the address at its own onion (MOSH-178), so
// a request reaches every one the link names, on a stream of its own.
#[test]
fn an_opener_keeps_a_stream_to_every_installation_the_link_names() {
    let dir = TempDirectory::new("mosh-tor-every-host");
    let (owner, arrivals) = MemoryOwner::new();
    let tor = owner.opener(&dir);
    tor.contact_routes()
        .unwrap()
        .join(ROOM, &[[7; 32], [8; 32]], &[channel("reply-aa")])
        .unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut streams = std::collections::HashSet::new();
    while streams.len() < 2 {
        assert!(Instant::now() < deadline, "reached {streams:?} only");
        let _ = tor.publish(ROOM, &channel("req"), b"to both");
        while let Ok((stream, frame)) = arrivals.recv_timeout(Duration::from_millis(100)) {
            if framed_message(&frame).is_some_and(|message| message.payload == b"to both") {
                streams.insert(stream);
            }
        }
    }
    assert_eq!(owner.dials(), 2, "one stream per installation");
}

fn peer() -> AccountId {
    AccountId::new("cc".repeat(32))
}

/// A DM peer at the owner's onion, asked for while Tor runs.
fn asked(tor: &TorDmTransport) {
    let counterpart = Counterpart {
        accounts: vec![peer()],
        onion: Some(crate::onion_address::OnionAddress::from_bytes([9; 32])),
        ..Default::default()
    };
    tor.note_counterpart("dm-room", &counterpart);
    tor.demand();
    tor.connect_peer(&peer()).unwrap();
}

/// Sends `body` to the DM peer until it reaches the owner, and returns the
/// stream it came on.
fn send(tor: &TorDmTransport, arrivals: &mpsc::Receiver<Arrival>, body: &[u8]) -> usize {
    let deadline = Instant::now() + PATIENCE;
    loop {
        assert!(Instant::now() < deadline, "{body:?} never reached the peer");
        let _ = tor.send_to_peer_stream(&peer(), body);
        if let Ok((stream, frame)) = arrivals.recv_timeout(Duration::from_millis(100)) {
            if frame == body {
                return stream;
            }
        }
    }
}

#[test]
fn a_dm_link_redials_its_peer_after_the_stream_dies() {
    let dir = TempDirectory::new("mosh-tor-link-redial");
    let (owner, arrivals) = MemoryOwner::new();
    let tor = owner.opener(&dir);
    asked(&tor);

    let before = send(&tor, &arrivals, b"before the restart");
    owner.restart();
    let after = send(&tor, &arrivals, b"after the restart");

    assert_ne!(before, after, "a new stream reached the restarted peer");
    assert_eq!(owner.dials(), 2, "one stream at a time");
}

// Regression: arti left a connect pending for minutes, and the dialer
// waited on it instead of trying again.
#[test]
fn a_connect_that_never_answers_is_given_up_and_tried_again() {
    let dir = TempDirectory::new("mosh-tor-link-hung");
    let (owner, arrivals) = MemoryOwner::new();
    owner.hung.store(1, Ordering::SeqCst);
    let tor = owner.opener(&dir);
    asked(&tor);

    let stream = send(&tor, &arrivals, b"after a hung connect");

    assert_eq!(stream, 2, "the second connect carried it");
}

// Regression: a phone back from the background was heard again at once,
// but the stream to it was dialled only after the backoff ran out, up to a
// minute in which nothing could be sent to it.
#[test]
fn a_peer_heard_again_is_redialled_without_waiting_out_the_backoff() {
    let dir = TempDirectory::new("mosh-tor-link-heard");
    let (owner, arrivals) = MemoryOwner::new();
    let tor = owner.opener(&dir);
    asked(&tor);
    send(&tor, &arrivals, b"before the restart");
    owner.restart();

    // Well inside the 2 s the dialer waits before its first redial.
    let deadline = Instant::now() + Duration::from_secs(1);
    let stream = loop {
        assert!(
            Instant::now() < deadline,
            "the heard peer was not redialled"
        );
        tor.peer_heard(&peer());
        let _ = tor.send_to_peer_stream(&peer(), b"after it was heard");
        if let Ok((stream, _)) = arrivals.recv_timeout(Duration::from_millis(50)) {
            break stream;
        }
    };

    assert_eq!(stream, 2, "one new stream carried it");
}
