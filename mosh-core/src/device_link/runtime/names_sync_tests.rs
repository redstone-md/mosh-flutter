//! Deterministic packet ordering through two authenticated runtime registers.
//! The process-global Moss identity requires independent processes for network
//! integration; these tests deliver captured packets to control each cadence.
use super::*;

struct Pair {
    left: DeviceLinkRuntime,
    right: DeviceLinkRuntime,
    store: Arc<Persistence>,
    _directory: TempDirectory,
}

impl Pair {
    fn new() -> Self {
        let fixture = Fixture::new();
        let right = DeviceLinkRuntime {
            deletion_last_pull: None,
            deletion_digests: Default::default(),
            deletion_pages: Default::default(),
            deletion_fragments: Default::default(),
            plus_sync: Default::default(),
            contact_sync: Default::default(),
            names: fixture.peer.chat_names().unwrap(),
            identity: fixture.peer,
            transport: LinkTransport::offline(&moss_peer_id(42)),
            exchange: None,
            phase: DeviceLinkPhase::Idle,
            error: None,
            delivery_last_send: None,
            delivery_started: Instant::now(),
            roster_last_send: None,
            names_last_pull: None,
            names_peer_digests: Default::default(),
            names_initial_pulls: Default::default(),
            names_pending_pages: Default::default(),
        };
        Self {
            left: fixture.runtime,
            right,
            store: fixture.store,
            _directory: fixture._directory,
        }
    }

    /// One elapsed cadence, followed by all replies before the next cadence.
    fn tick(&mut self) -> usize {
        self.left.names_last_pull = None;
        self.right.names_last_pull = None;
        self.left.sync_names().unwrap();
        self.right.sync_names().unwrap();
        let mut sent = 0;
        for _ in 0..8 {
            let left = std::mem::take(&mut self.left.transport.sent_packets);
            let right = std::mem::take(&mut self.right.transport.sent_packets);
            if left.is_empty() && right.is_empty() {
                return sent;
            }
            sent += left.len() + right.len();
            for packet in left {
                self.right.receive(&packet).unwrap();
            }
            self.right.sync_names().unwrap();
            for packet in right {
                self.left.receive(&packet).unwrap();
            }
            self.left.sync_names().unwrap();
        }
        panic!("name replies did not settle within one cadence");
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            if self.tick() == 0 {
                assert_eq!(self.tick(), 0);
                assert!(!self.left.chat_names_snapshot().unwrap().pending);
                assert!(!self.right.chat_names_snapshot().unwrap().pending);
                return;
            }
        }
        panic!("name registers continued sending after matching");
    }

    fn restart_left(&mut self) {
        self.left = offline_runtime(&self.store);
    }
}

#[test]
fn matching_registers_stop_sending_again_after_only_one_runtime_restarts() {
    let mut pair = Pair::new();
    pair.settle();
    pair.left
        .rename_chat("channel:general", "Existing")
        .unwrap();
    pair.settle();
    pair.restart_left();
    pair.settle();
    assert_eq!(pair.left.names.name("channel:general"), Some("Existing"));
    assert_eq!(pair.right.names.name("channel:general"), Some("Existing"));
}

#[test]
fn either_acknowledged_writer_can_rename_without_endless_reciprocal_pulls() {
    let mut pair = Pair::new();
    pair.settle();
    pair.left.rename_chat("channel:general", "First").unwrap();
    pair.settle();
    assert_eq!(pair.right.names.name("channel:general"), Some("First"));
    pair.right.rename_chat("channel:general", "Second").unwrap();
    pair.settle();
    assert_eq!(pair.left.names.name("channel:general"), Some("Second"));
    pair.left.reset_chat_name("channel:general").unwrap();
    pair.settle();
    assert_eq!(pair.right.names.name("channel:general"), None);
}

#[test]
fn an_existing_linked_device_obtains_and_persists_a_private_account_certificate() {
    let mut pair = Pair::new();
    assert!(pair.right.identity.account_certificate().unwrap().is_none());
    pair.settle();
    let certificate = pair.right.identity.account_certificate().unwrap().unwrap();
    assert_eq!(certificate.root, pair.left.identity.roster().user_id());
    assert_eq!(
        certificate.subject(),
        pair.right.identity.device().signing_public_key
    );
    pair.right.identity.reload().unwrap();
    assert!(pair.right.identity.account_certificate().unwrap().is_some());
    let subject = pair.right.identity.device().signing_public_key.clone();
    let proof = crate::message_deletion::ownership::create(
        Some(pair.right.identity.persistence()),
        Some(&pair.right.identity.device().moss_peer_id),
        &subject,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        crate::message_deletion::ownership::verify(&proof, &subject).unwrap(),
        certificate.root
    );
    assert!(!proof.contains(&pair.right.identity.device().moss_peer_id));
    assert!(!proof.contains(&pair.left.identity.device().moss_peer_id));
}

#[path = "contact_sync_tests.rs"]
mod contact_sync_tests;
