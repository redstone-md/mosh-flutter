use super::*;
use crate::chat_names::{ChatNameErrorKind, NameRecord, NameVersion};
use crate::device_link::names_wire::{self, NameMessage};
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

#[path = "names_bootstrap_tests.rs"]
mod bootstrap;
#[path = "deletion_tests.rs"]
mod deletion;
#[path = "names_sync_tests.rs"]
mod sync;

struct Fixture {
    runtime: DeviceLinkRuntime,
    peer: DeviceIdentity,
    store: Arc<Persistence>,
    _directory: TempDirectory,
}

/// The Moss peer id of the installation a key seed stands for.
fn moss_peer_id(seed: u8) -> String {
    hex::encode(
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .as_bytes(),
    )
}

/// This installation's runtime over `store`, on a transport that reaches no
/// one: each test delivers the packets it wants by hand.
fn offline_runtime(store: &Arc<Persistence>) -> DeviceLinkRuntime {
    DeviceLinkRuntime::with_transport(LinkTransport::offline(&moss_peer_id(41)), store.clone())
        .unwrap()
}

impl Fixture {
    fn new() -> Self {
        let directory = TempDirectory::new("mosh-names-runtime");
        let store = Arc::new(
            Persistence::open_with_dek(&directory.path().join("local"), [41; 32]).unwrap(),
        );
        let mut runtime = offline_runtime(&store);
        let remote_store =
            Arc::new(Persistence::open_with_dek(&directory.path().join("peer"), [42; 32]).unwrap());
        let mut peer = DeviceIdentity::open(remote_store, &moss_peer_id(42)).unwrap();
        let roster = runtime
            .identity
            .roster()
            .extend(peer.device().clone(), &runtime.identity.key())
            .unwrap();
        runtime.identity.adopt_roster(roster.clone()).unwrap();
        let mut record = peer.record.clone();
        record.roster = roster;
        peer.update(record).unwrap();
        Self {
            runtime,
            peer,
            store,
            _directory: directory,
        }
    }

    fn prepare_reply(&mut self, peer: &str, message: &mut NameMessage) {
        if let NameMessage::Batch { request_id, .. } = message {
            let roster_hash = self.runtime.identity.roster().digest().unwrap();
            if self
                .runtime
                .names_pending_pages
                .get(peer)
                .is_none_or(|page| page.roster_hash != roster_hash)
            {
                self.runtime.names_peer_digests.remove(peer);
                self.runtime.names_last_pull = None;
                self.runtime.sync_names().unwrap();
            }
            *request_id = self
                .runtime
                .names_pending_pages
                .get(peer)
                .unwrap()
                .request_id;
        }
    }

    fn receive(&mut self, mut message: NameMessage) -> Result<()> {
        self.prepare_reply(&self.peer.device().device_id.clone(), &mut message);
        let packet = names_wire::seal(
            &self.peer,
            &self.runtime.identity.device().device_id,
            message,
        )
        .unwrap();
        self.runtime.receive(&packet)
    }

    fn batch(&mut self, counter: u64, next: Option<String>) {
        self.receive(NameMessage::Batch {
            request_id: [0; 16],
            records: vec![NameRecord {
                key: "channel:general".into(),
                name: Some("Existing".into()),
                version: NameVersion {
                    counter,
                    actor: self.peer.device().device_id.clone(),
                },
            }],
            next,
        })
        .unwrap();
    }

    fn sync(&mut self) {
        self.runtime.names_last_pull = None;
        self.runtime.transport.sent_packets.clear();
        self.runtime.sync_names().unwrap();
    }

    fn restart(&mut self) {
        self.runtime = offline_runtime(&self.store);
    }
}

#[test]
fn a_sync_right_after_a_pull_sends_nothing() {
    let mut fixture = Fixture::new();
    fixture.sync();
    assert_eq!(fixture.runtime.transport.sent_packets.len(), 1);
    fixture.runtime.transport.sent_packets.clear();
    // However long this test runs, the pull just made stays recent.
    assert!(fixture.runtime.names_last_pull.is_some());
    fixture.runtime.names_last_pull =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(3600));
    fixture.runtime.sync_names().unwrap();
    assert!(fixture.runtime.transport.sent_packets.is_empty());
}

#[test]
fn a_full_page_of_names_points_to_the_next_page() {
    let mut fixture = Fixture::new();
    fixture.batch(20, None);
    for index in 0..16 {
        let key = format!("channel:{index:02}");
        fixture.runtime.rename_chat(&key, "Name").unwrap();
    }
    fixture
        .receive(NameMessage::Request {
            after: None,
            request_id: [0; 16],
        })
        .unwrap();
    let reply = fixture.runtime.transport.sent_packets.last().unwrap();
    let NameMessage::Batch { next, .. } = names_wire::open(&fixture.peer, reply).unwrap().1 else {
        panic!("expected a page of names");
    };
    assert_eq!(next.as_deref(), Some("channel:15"));
}

#[test]
fn matching_saved_names_stop_full_pulls_until_a_local_write() {
    let mut fixture = Fixture::new();
    fixture.batch(20, None);
    fixture
        .receive(NameMessage::Saved {
            digest: fixture.runtime.names.digest(),
        })
        .unwrap();
    fixture.sync();
    assert!(fixture.runtime.transport.sent_packets.is_empty());
    fixture
        .runtime
        .rename_chat("channel:general", "New")
        .unwrap();
    fixture.sync();
    assert_eq!(fixture.runtime.transport.sent_packets.len(), 1);
    fixture
        .receive(NameMessage::Saved {
            digest: fixture.runtime.names.digest(),
        })
        .unwrap();
    fixture
        .receive(NameMessage::Request {
            after: None,
            request_id: [0; 16],
        })
        .unwrap();
    assert!(!fixture.runtime.chat_names_snapshot().unwrap().pending);
    fixture.sync();
    assert!(fixture.runtime.transport.sent_packets.is_empty());
}

#[test]
fn a_new_linked_writer_waits_for_all_pages_then_uses_the_imported_clock() {
    let mut fixture = Fixture::new();
    for result in [
        fixture.runtime.rename_chat("channel:general", "Too early"),
        fixture.runtime.reset_chat_name("channel:general"),
    ] {
        assert_eq!(result.unwrap_err().kind, ChatNameErrorKind::Unavailable);
    }
    fixture.batch(20, Some("channel:general".into()));
    fixture.restart();
    assert_eq!(
        fixture
            .runtime
            .rename_chat("channel:general", "Still early")
            .unwrap_err()
            .kind,
        ChatNameErrorKind::Unavailable
    );
    fixture
        .receive(NameMessage::Batch {
            request_id: [0; 16],
            records: vec![],
            next: None,
        })
        .unwrap();
    fixture
        .runtime
        .rename_chat("channel:general", "Accepted")
        .unwrap();
    let saved = fixture.runtime.names.page(None).pop().unwrap();
    assert_eq!(saved.version.counter, 21);
    fixture.restart();
    assert_eq!(
        fixture.runtime.chat_names_snapshot().unwrap().entries[0].name,
        "Accepted"
    );
    fixture.runtime.reset_chat_name("channel:general").unwrap();
    assert!(fixture
        .runtime
        .chat_names_snapshot()
        .unwrap()
        .entries
        .is_empty());
}

#[test]
fn an_empty_initial_pull_enables_offline_writes_across_restart() {
    let mut fixture = Fixture::new();
    fixture
        .receive(NameMessage::Batch {
            request_id: [0; 16],
            records: vec![],
            next: None,
        })
        .unwrap();
    fixture.restart();
    fixture
        .runtime
        .rename_chat("channel:new", "Offline")
        .unwrap();
    assert_eq!(
        fixture.runtime.chat_names_snapshot().unwrap().entries[0].name,
        "Offline"
    );
}

#[test]
fn a_saved_digest_cannot_replace_the_initial_pull() {
    let mut fixture = Fixture::new();
    fixture
        .receive(NameMessage::Saved {
            digest: fixture.runtime.names.digest(),
        })
        .unwrap();
    assert!(fixture.runtime.chat_names_snapshot().unwrap().pending);
    fixture.sync();
    assert_eq!(fixture.runtime.transport.sent_packets.len(), 1);
    fixture
        .receive(NameMessage::Batch {
            request_id: [0; 16],
            records: vec![],
            next: None,
        })
        .unwrap();
    fixture.sync();
    assert!(fixture.runtime.transport.sent_packets.is_empty());
    assert!(!fixture.runtime.chat_names_snapshot().unwrap().pending);
}

#[test]
fn a_refused_initial_save_neither_acknowledges_nor_enables_writes() {
    let mut fixture = Fixture::new();
    fixture.sync();
    let fault = fixture.store.refuse_chat_name_writes();
    fixture.runtime.transport.sent_packets.clear();
    let result = fixture.receive(NameMessage::Batch {
        request_id: [0; 16],
        records: vec![],
        next: None,
    });
    assert_eq!(result.unwrap_err().kind, DeviceLinkErrorKind::Storage);
    assert!(fixture.runtime.transport.sent_packets.is_empty());
    drop(fault);
    fixture.restart();
    assert_eq!(
        fixture
            .runtime
            .rename_chat("channel:new", "Too early")
            .unwrap_err()
            .kind,
        ChatNameErrorKind::Unavailable
    );
    fixture
        .receive(NameMessage::Batch {
            request_id: [0; 16],
            records: vec![],
            next: None,
        })
        .unwrap();
    fixture
        .runtime
        .rename_chat("channel:new", "Accepted")
        .unwrap();
}
