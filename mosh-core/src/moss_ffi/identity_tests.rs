//! The account a node serves and the network id it runs under (ADR 0059).
use super::*;
use crate::account_id::AccountId;
use crate::account_key::{replace_test_keystore, AccountKeyStore};

unsafe extern "C" fn no_public_key(_handle: MossHandle) -> *mut u8 {
    std::ptr::null_mut()
}

#[test]
fn initialization_rejects_a_node_without_a_network_id() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    let mut missing_public = MossFfiRuntime::load_default().unwrap();
    missing_public.get_public_key = no_public_key;
    assert!(Arc::new(missing_public)
        .init_node("missing-public", &node_config(0, None))
        .is_err());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    assert!(runtime.init_node("verified", &node_config(0, None)).is_ok());
}

struct MemStore(Mutex<Option<Vec<u8>>>);

impl AccountKeyStore for MemStore {
    fn load_account_key(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save_account_key(&self, bytes: &[u8]) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
}

/// The account key signs; the node only gets a network id. Every node
/// born for one account has a new id, and none of them is the account
/// (ADR 0059).
#[test]
fn every_node_of_an_account_has_a_network_id_of_its_own() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let store = Arc::new(MemStore(Mutex::new(None)));
    let _restore = replace_test_keystore(Some(store.clone()));
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let first = runtime.init_node("first", &node_config(0, None)).unwrap();
    let second = runtime.init_node("second", &node_config(0, None)).unwrap();

    let saved = store
        .load_account_key()
        .unwrap()
        .expect("the account key is saved");
    let account = AccountId::of_signer(&crate::account_key::decode(&saved).unwrap());
    assert_eq!(first.account(), account);
    assert_eq!(second.account(), account);
    let (first_id, second_id) = (
        first.public_key_hex().unwrap(),
        second.public_key_hex().unwrap(),
    );
    assert_ne!(first_id, second_id);
    assert_ne!(first_id, account.as_str());
    assert_ne!(second_id, account.as_str());
}

#[test]
fn keyless_node_fault_is_scoped_to_the_requesting_thread() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    let node = Arc::new(
        moss.init_node("keyless-isolation", &node_config(0, None))
            .unwrap(),
    );
    assert!(node.public_key_hex().is_some());
    let _fault = public_key_unavailable_next_node();
    let background = node.clone();
    assert!(
        std::thread::spawn(move || background.public_key_hex())
            .join()
            .unwrap()
            .is_some(),
        "background device services cannot consume another test's keyless-node fault"
    );
    assert!(node.public_key_hex().is_none());
    assert!(node.public_key_hex().is_some());
}

/// Two real nodes on loopback: a packet reaches a node by its network id,
/// never by its account, and the sender shows up under its own network id.
/// After a rotation the old id leads nowhere and the new one works.
#[test]
fn a_node_is_reached_by_its_network_id_never_by_its_account() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    drain_received_messages();
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let alice = runtime
        .init_node("rotation", &node_config(0, None))
        .unwrap();
    alice.set_packet_callback().unwrap();
    alice.start().unwrap();
    let info: serde_json::Value = serde_json::from_str(&alice.mesh_info_json().unwrap()).unwrap();
    let address = format!("127.0.0.1:{}", info["listen_port"]);
    let bob = runtime
        .init_node("rotation", &node_config(0, None))
        .unwrap();
    bob.start().unwrap();
    let bob_id = bob.public_key_hex().unwrap();
    assert_ne!(bob_id, bob.account().as_str());

    let first = alice.public_key_hex().unwrap();
    bob.connect(&address).unwrap();
    assert_eq!(
        deliver(&bob, &first, b"to-first-node"),
        Some(bob_id.clone())
    );
    assert!(bob
        .send_to_peer(alice.account().as_str(), b"to-account")
        .is_err());

    alice.rotate_network_id();
    let second = alice.public_key_hex().unwrap();
    assert_ne!(second, first);
    bob.connect(&address).unwrap();
    assert_eq!(deliver(&bob, &second, b"to-second-node"), Some(bob_id));
    assert_eq!(deliver(&bob, &first, b"to-the-old-node"), None);
}

/// Members of a joined room learn where each other's account runs, from
/// the announcement its node signs there, and follow a rotation.
#[test]
fn room_members_learn_each_others_node_and_follow_a_rotation() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    drain_received_messages();
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let room = format!("announce-{}", rand::random::<u64>());
    let members: Vec<Arc<MossNode>> = (0..2)
        .map(|_| {
            let node = runtime
                .init_node("announce", &node_config(0, None))
                .unwrap();
            node.set_message_callback().unwrap();
            node.start().unwrap();
            node.join_room(&room).unwrap();
            node.announce_in(&room);
            let node = Arc::new(node);
            announce_while_alive(&node);
            node
        })
        .collect();
    let (alice, bob) = (&members[0], &members[1]);
    let info: serde_json::Value = serde_json::from_str(&alice.mesh_info_json().unwrap()).unwrap();
    bob.connect(&format!("127.0.0.1:{}", info["listen_port"]))
        .unwrap();

    let learned = |of: &MossNode| {
        let book = crate::node_addresses::book();
        wait_until(|| book.node_of(&of.account()) == of.public_key_hex())
    };
    assert!(learned(alice), "Bob never learned Alice's node");
    assert!(learned(bob), "Alice never learned Bob's node");
    alice.rotate_network_id();
    assert!(learned(alice), "Bob never followed Alice to her new node");
}

/// Polls `done` over real network activity for up to ten seconds.
fn wait_until(done: impl Fn() -> bool) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        // test-policy: wait MOSH-178 -- real room gossip between two Moss nodes has no completion event
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Sends `payload` from `from` to `to` until it arrives, and answers the
/// sender id the receiver saw, or `None` when it never arrived. A real
/// network gate: delivery over loopback has no completion event to await.
fn deliver(from: &MossNode, to: &str, payload: &[u8]) -> Option<String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let _ = from.send_to_peer(to, payload);
        let arrived = drain_received_messages()
            .into_iter()
            .find(|message| message.payload == payload);
        if let Some(message) = arrived {
            return message
                .channel
                .strip_prefix(super::PACKET_INBOX_CHANNEL_PREFIX)
                .map(str::to_owned);
        }
        // test-policy: wait MOSH-178 -- real loopback delivery between two Moss nodes has no completion event
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}
