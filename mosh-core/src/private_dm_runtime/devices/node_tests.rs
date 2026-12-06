//! The shared moss node behind a device link, on a real node.
use super::{DeviceNode, MossDeviceNode};
use crate::account_id::AccountId;
use crate::attachment_store::AttachmentStore;
use crate::device_link::identity::DeviceIdentity;
use crate::moss_ffi::{MossFfiRuntime, MOSS_TEST_LOCK};
use crate::persistence::Persistence;
use crate::private_dm_runtime::tests::fresh_store;
use crate::private_dm_runtime::{MossDmTransport, PrivateDmRuntime};
use crate::shared_node::SharedMossNode;
use crate::test_temp_directory::TempDirectory;
use std::sync::Arc;

fn shared_node() -> Arc<SharedMossNode> {
    SharedMossNode::new(Arc::new(MossFfiRuntime::load_default().unwrap()))
}

/// A store whose installation was linked under another moss peer id.
fn linked_store(directory: &TempDirectory) -> Arc<Persistence> {
    let store = fresh_store(&directory.path().join("history.redb"), [83; 32]);
    let earlier_peer = ed25519_dalek::SigningKey::from_bytes(&[5; 32]).verifying_key();
    DeviceIdentity::open(store.clone(), &hex::encode(earlier_peer.as_bytes())).unwrap();
    store
}

mod from_shared_node {
    use super::*;

    #[test]
    fn a_linked_installation_starts_the_node_to_speak_for_its_device() {
        let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let directory = TempDirectory::new("mosh-dm-device-node");
        let store = linked_store(&directory);
        let attachments = Arc::new(AttachmentStore::new(directory.path()).unwrap());
        let shared = shared_node();
        let mut runtime = PrivateDmRuntime::from_shared_node(
            shared.clone(),
            MossDmTransport::new(shared.clone()),
            attachments,
            Some(store),
        );

        runtime.list_sessions().unwrap();
        assert!(shared.current().is_some());
    }
}

mod peer_id {
    use super::*;

    #[test]
    fn a_running_node() {
        let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let directory = TempDirectory::new("mosh-dm-device-node");
        let store = fresh_store(&directory.path().join("history.redb"), [83; 32]);
        let shared = shared_node();
        let running = shared.acquire(0, None).unwrap();
        let mut node = MossDeviceNode::new(shared.clone());

        assert_eq!(
            node.account(&store).ok().map(AccountId::into_string),
            Some(running.account().into_string())
        );
        drop(node);
        assert!(shared.current().is_some(), "the link never held the node");
        shared.release();
    }

    #[test]
    fn a_stopped_node_and_a_linked_installation() {
        let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let directory = TempDirectory::new("mosh-dm-device-node");
        let store = linked_store(&directory);
        let shared = shared_node();
        let mut node = MossDeviceNode::new(shared.clone());

        let account = node.account(&store).unwrap().into_string();
        assert_eq!(account, shared.current().unwrap().account().into_string());
        drop(node);
        assert!(
            shared.current().is_none(),
            "dropping the link released the node"
        );
    }

    #[test]
    fn a_stopped_node_and_no_linked_installation() {
        let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let directory = TempDirectory::new("mosh-dm-device-node");
        let store = fresh_store(&directory.path().join("history.redb"), [83; 32]);
        let shared = shared_node();
        let mut node = MossDeviceNode::new(shared.clone());

        assert_eq!(
            node.account(&store).unwrap_err().to_string(),
            "codec error: invalid DM device authorization"
        );
        assert!(shared.current().is_none());
    }
}
