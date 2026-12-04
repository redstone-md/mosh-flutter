//! Two installations exchange a message through their .onion addresses over
//! the live Tor network (MOSH-175). This is the one test that runs real arti;
//! the route policy itself is tested on the in-memory nets.
//!
//! Each side is a DM runtime whose direct path is a Moss stand-in that
//! carries nothing, so the invitation, the MLS handshake and the text can
//! only cross through Tor.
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
    PublishError, RoutedDmTransport, StartSessionRequest, TorDirs, TorDmTransport,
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
    dir: PathBuf,
}

impl Installation {
    fn start(name: &str, started: Instant) -> Self {
        let dir = std::env::temp_dir().join(format!("mosh-tor-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tor = TorDmTransport::start(TorDirs::under(&dir));
        wait_for("an onion address", started, || tor.local_onion());
        let account = AccountId::new(name.repeat(64 / name.len()));
        let transport = RoutedDmTransport::new(
            Arc::new(NoMoss(account)),
            tor,
            AnonymitySettings::new(false),
        );
        let attachments = Arc::new(AttachmentStore::new(dir.join("attachments")).unwrap());
        Self {
            runtime: PrivateDmRuntime::with_transport(transport, attachments, None),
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
fn two_installations_exchange_a_message_through_their_onions() {
    let started = Instant::now();
    let mut alice = Installation::start("a", started);
    let mut bob = Installation::start("b", started);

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
}
