//! A shared node built suspended, as Android builds it with background work
//! saved off, on a real Moss.
use super::*;
use crate::private_group_runtime::test_store::open_test_store;
use crate::test_temp_directory::TempDirectory;

/// MOSH-172: Moss_Stop on a node that never started answers NOT_STARTED,
/// and the failure kept the node, and so background delivery, down on
/// every launch after.
#[test]
fn a_node_born_suspended_comes_up_and_resumes() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = TempDirectory::new("shared-node-suspended");
    let store = Arc::new(open_test_store(&directory.path().join("store")));
    let _identity = crate::account_key::replace_test_keystore(Some(store));
    let moss = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
    let shared = SharedMossNode::new(moss);
    shared.start_suspended_if_idle(true);

    let node = shared.acquire(0, None).expect("a suspended node is built");
    assert!(!node.transport_running());

    node.resume_transport().expect("the suspended node resumes");
    assert!(node.transport_running());
    node.suspend_transport().expect("and suspends again");
    assert!(!node.transport_running());
}
