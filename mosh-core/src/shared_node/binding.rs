//! Choosing the network interface the shared node runs on while it is up.
use super::*;

impl SharedMossNode {
    /// Binds every node from now on to `bind`; `None` returns to the OS
    /// routing table. The running node takes it when it is next replaced,
    /// which the caller asks for through the same path that rotates a
    /// network id, so rooms and calls hear that the node moved. Nothing here
    /// waits on Moss.
    pub(crate) fn rebind(&self, bind: Option<String>) {
        let state = self.lock();
        crate::moss_ffi::set_bind_interface(bind.clone());
        if let Some(node) = state.node.as_ref() {
            node.set_binding(bind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::private_group_runtime::test_store::open_test_store;
    use crate::test_temp_directory::TempDirectory;

    /// Restores the process-wide binding the test started with.
    struct RestoreBinding(Option<String>);

    impl Drop for RestoreBinding {
        fn drop(&mut self) {
            crate::moss_ffi::set_bind_interface(self.0.take());
        }
    }

    fn shared_node() -> Arc<SharedMossNode> {
        let moss = Arc::new(MossFfiRuntime::load_default().expect("Moss runtime should load"));
        SharedMossNode::new(moss)
    }

    fn physical_adapter() -> Option<String> {
        let interfaces = crate::network_inventory::list_interfaces().ok()?;
        crate::vpn_follow::follow(&interfaces).map(|iface| iface.name.clone())
    }

    /// The whole point of a live rebind: the same node object keeps its
    /// rooms and keeps running, on a native node born with the new binding.
    #[test]
    fn a_running_node_moves_to_an_adapter_and_back_without_a_restart() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _binding = RestoreBinding(crate::moss_ffi::current_bind_interface());
        let directory = TempDirectory::new("shared-node-rebind");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let _identity = crate::account_key::replace_test_keystore(Some(store));
        let shared = shared_node();
        let node = shared.acquire(0, None).expect("node starts");
        let room = format!("rebind-{}", rand::random::<u64>());
        node.join_room(&room).expect("join");
        node.subscribe_room(&room, "chat").expect("subscribe");
        let born = node.public_key_hex().expect("network id");

        shared.rebind(None);
        node.rotate_network_id();
        assert_eq!(crate::moss_ffi::current_bind_interface(), None);
        assert!(node.transport_running());
        assert!(node.subscribed_to_room(&room, "chat"));
        let unbound = node.public_key_hex().expect("network id");
        assert_ne!(unbound, born, "a replacement node, not the old one");

        // A host with no connected adapter still proved the swap above.
        if let Some(adapter) = physical_adapter() {
            shared.rebind(Some(adapter.clone()));
            node.rotate_network_id();
            assert_eq!(crate::moss_ffi::current_bind_interface(), Some(adapter));
            assert!(node.transport_running());
            assert!(node.subscribed_to_room(&room, "chat"));
            assert_ne!(node.public_key_hex().expect("network id"), unbound);
        }
        shared.release();
    }

    /// An adapter that vanished between the inventory and the bind must
    /// cost the binding, never the node, and the app must stop reporting a
    /// bypass that is not in force.
    #[test]
    fn an_adapter_moss_refuses_leaves_the_node_running_on_default_routing() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _binding = RestoreBinding(crate::moss_ffi::current_bind_interface());
        let directory = TempDirectory::new("shared-node-rebind-refused");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let _identity = crate::account_key::replace_test_keystore(Some(store));
        let shared = shared_node();
        let node = shared.acquire(0, None).expect("node starts");

        shared.rebind(Some("mosh-no-such-adapter".into()));
        node.rotate_network_id();
        assert!(node.transport_running());
        assert_eq!(crate::moss_ffi::current_bind_interface(), None);
        shared.release();
    }

    /// A suspended node has no native node to replace; it must stay
    /// suspended, and resume even when the adapter chosen meanwhile is gone.
    #[test]
    fn a_suspended_node_resumes_past_a_binding_that_went_stale() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _binding = RestoreBinding(crate::moss_ffi::current_bind_interface());
        let directory = TempDirectory::new("shared-node-rebind-suspended");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let _identity = crate::account_key::replace_test_keystore(Some(store));
        let shared = shared_node();
        shared.start_suspended_if_idle(true);
        let node = shared.acquire(0, None).expect("a suspended node is built");

        shared.rebind(Some("mosh-no-such-adapter".into()));
        assert!(!node.transport_running(), "a rebind never resumes a node");
        node.resume_transport()
            .expect("resumes despite a stale adapter");
        assert!(node.transport_running());
        assert_eq!(crate::moss_ffi::current_bind_interface(), None);
        shared.release();
    }
}
