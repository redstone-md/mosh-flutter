//! Two installations talk through .onion addresses over the live Tor
//! network (MOSH-175, MOSH-177). This is the one test that runs real arti;
//! the route policy and the request protocol are tested on the in-memory
//! nets.
//!
//! Each side is a DM runtime whose direct path is a Moss stand-in that
//! carries nothing, so the invitation, the MLS handshake and the text can
//! only cross through Tor. Then one hosts a contact address route, an onion
//! service keyed from a seed, and the other sends a request frame to it and
//! hears the answer on the same stream.
//!
//! Run it explicitly: `cargo test --test tor_dm -- --ignored --nocapture`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mosh_core::account_id::AccountId;
use mosh_core::attachment_store::AttachmentStore;
use mosh_core::moss_ffi::MossReceivedMessage;
use mosh_core::private_dm_runtime::{
    AcceptInviteRequest, AnonymitySettings, DmTransport, MeshInfo, PeerTransport, PrivateDmRuntime,
    PublishError, RoutedDmTransport, StartSessionRequest, TorDirs, TorDmTransport, TorPhase,
};

/// A fresh Tor reaches the network and publishes a descriptor within
/// minutes; past this the network, not the code, is the problem.
const DEADLINE: Duration = Duration::from_secs(600);

/// The direct path with nobody on it.
struct NoMoss(AccountId);

impl DmTransport for NoMoss {
    fn open_room(&self, _: &str, _: &[String], _: u16, _: Option<String>) -> Result<(), String> {
        Ok(())
    }
    fn close_room(&self, _: &str, _: &[String], _: &str) {}
    fn publish(&self, _: &str, _: &str, _: &[u8]) -> Result<(), PublishError> {
        Err(PublishError::NoPeers("no moss here".into()))
    }
    fn connect_peer(&self, _: &AccountId) -> Result<(), String> {
        Err("no moss here".into())
    }
    fn reach(&self, _: &AccountId) -> PeerTransport {
        PeerTransport::None
    }
    fn reach_in(&self, _: &AccountId, _: &MeshInfo) -> PeerTransport {
        PeerTransport::None
    }
    fn local_account(&self) -> Option<AccountId> {
        Some(self.0.clone())
    }
    fn mesh_info(&self) -> Option<MeshInfo> {
        Some(MeshInfo::default())
    }
    fn drain(&self) -> Vec<MossReceivedMessage> {
        Vec::new()
    }
}

struct Installation {
    runtime: PrivateDmRuntime,
    tor: Arc<TorDmTransport>,
    dir: PathBuf,
}

impl Installation {
    fn start(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mosh-tor-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tor = TorDmTransport::new(TorDirs::under(&dir));
        assert!(tor.local_onion().is_some(), "known before Tor runs");
        assert_eq!(tor.status().phase, TorPhase::Idle, "nothing needs it yet");
        let account = AccountId::new(name.repeat(64 / name.len()));
        let transport = RoutedDmTransport::new(
            Arc::new(NoMoss(account)),
            tor.clone(),
            AnonymitySettings::new(false),
        );
        let attachments = Arc::new(AttachmentStore::new(dir.join("attachments")).unwrap());
        Self {
            runtime: PrivateDmRuntime::with_transport(transport, attachments, None),
            tor,
            dir,
        }
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Polls `ready` until it answers, or fails the test at the deadline.
fn wait_for<T>(what: &str, started: Instant, mut ready: impl FnMut() -> Option<T>) -> T {
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(started.elapsed() < DEADLINE, "timed out waiting for {what}");
        // test-policy: wait MOSH-175 -- Tor bootstrap and descriptor publication run on the live network's clock
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[test]
// test-policy: skip MOSH-175 -- reaches the live Tor network; run with --ignored
#[ignore = "network: reaches the live Tor network"]
fn two_installations_talk_through_their_onions() {
    let started = Instant::now();
    let mut alice = Installation::start("a");
    let mut bob = Installation::start("b");

    let invite = alice
        .runtime
        .create_invite(StartSessionRequest {
            display_name: "Alice".to_string(),
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
    assert!(
        invite.invite_uri.contains(".onion"),
        "{}",
        invite.invite_uri
    );
    bob.runtime
        .accept_invite(AcceptInviteRequest {
            invite_uri: invite.invite_uri.clone(),
            display_name: "Bob".to_string(),
            listen_port: 0,
            static_peer: None,
            in_person: false,
        })
        .unwrap();
    let session = invite.session_id;
    alice
        .runtime
        .send_message(&session, "привет через Tor".to_string())
        .unwrap();

    let snapshot = wait_for("the message at Bob", started, || {
        alice.runtime.service();
        bob.runtime.service();
        let snapshot = bob.runtime.poll_session(&session).ok()?;
        snapshot
            .messages
            .iter()
            .any(|message| message.body == "привет через Tor")
            .then_some(snapshot)
    });
    assert_eq!(snapshot.transport, PeerTransport::Tor);
    eprintln!(
        "tor_dm: message delivered through Tor {:.1}s after both installations started",
        started.elapsed().as_secs_f64()
    );
    contact_route_answers_on_its_own_stream(&alice.tor, &bob.tor, Instant::now());
    a_wake_tunnel_reaches_its_target_through_tor(&alice.tor, &bob.tor, Instant::now());
}

/// The loopback tunnel anonymous wakes take: Alice's tunnel answers a
/// CONNECT only once Tor has reached its target, here Bob's .onion.
fn a_wake_tunnel_reaches_its_target_through_tor(
    alice: &TorDmTransport,
    bob: &TorDmTransport,
    started: Instant,
) {
    use std::io::{Read as _, Write as _};
    let target = bob.local_onion().unwrap().to_string();
    let answer = wait_for("a CONNECT through the tunnel", started, || {
        let port = alice.tunnel(target.clone(), 443).ok()?;
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        client
            .write_all(format!("CONNECT {target}:443 HTTP/1.1\r\n\r\n").as_bytes())
            .ok()?;
        let mut answer = [0; 12];
        client.read_exact(&mut answer).ok()?;
        Some(answer).filter(|answer| answer == b"HTTP/1.1 200")
    });
    assert_eq!(&answer, b"HTTP/1.1 200");
    eprintln!(
        "tor_dm: wake tunnel connected {:.1}s after it was opened",
        started.elapsed().as_secs_f64()
    );
}

/// Alice hosts a contact route, Bob joins it by its key alone and asks; the
/// answer comes back on his stream, the only channel he listens on.
fn contact_route_answers_on_its_own_stream(
    alice: &TorDmTransport,
    bob: &TorDmTransport,
    started: Instant,
) {
    let seed = [42; 32];
    let host_public = ed25519_dalek::SigningKey::from_bytes(&seed)
        .verifying_key()
        .to_bytes();
    let room = "contact-00112233445566778899aabbccddeeff";
    let request = format!("{room}-req");
    let reply = format!("{room}-reply-0123456789abcdef");
    let alice_routes = alice.contact_routes().unwrap();
    let bob_routes = bob.contact_routes().unwrap();
    alice_routes
        .host(room, &seed, std::slice::from_ref(&request))
        .unwrap();
    bob_routes
        .join(room, &[host_public], std::slice::from_ref(&reply))
        .unwrap();
    let asked = wait_for("the request at Alice", started, || {
        let _ = bob.publish(room, &request, b"request");
        alice
            .drain()
            .into_iter()
            .find(|frame| frame.channel == request)
    });
    assert_eq!(asked.payload, b"request");
    let answer = wait_for("the answer at Bob", started, || {
        let _ = alice.publish(room, &reply, b"answer");
        bob.drain().into_iter().find(|frame| frame.channel == reply)
    });
    assert_eq!(answer.payload, b"answer");
    eprintln!(
        "tor_dm: contact route answered {:.1}s after it was hosted",
        started.elapsed().as_secs_f64()
    );
}
