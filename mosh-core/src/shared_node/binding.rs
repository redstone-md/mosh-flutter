//! Moving the shared node to another network interface while it runs.
use super::*;

impl SharedMossNode {
    /// Binds every node from now on to `bind`, and moves the running one
    /// there. `None` returns to the OS routing table. The app-wide binding is
    /// updated first, under the node lock, so a node born concurrently cannot
    /// start on the interface that was just left.
    pub(crate) fn rebind(&self, bind: Option<String>) -> Result<(), SharedNodeError> {
        let state = self.lock();
        crate::moss_ffi::set_bind_interface(bind.clone());
        if let Some(node) = state.node.as_ref() {
            node.rebind_transport(bind)?;
        }
        Ok(())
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

        let Some(adapter) = physical_adapter() else {
            eprintln!("no physical IPv4 adapter; live adapter bind not exercised");
            return;
        };
        shared.rebind(Some(adapter.clone())).expect("rebind");
        assert_eq!(crate::moss_ffi::current_bind_interface(), Some(adapter));
        assert!(node.transport_running());
        assert!(node.subscribed_to_room(&room, "chat"));
        assert_ne!(node.public_key_hex().expect("network id"), born);

        shared.rebind(None).expect("unbind");
        assert_eq!(crate::moss_ffi::current_bind_interface(), None);
        assert!(node.transport_running());
        shared.release();
    }

    /// An adapter that vanished between the inventory and the bind must
    /// cost the binding, never the node.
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

        shared
            .rebind(Some("mosh-no-such-adapter".into()))
            .expect("falls back instead of failing");
        assert!(node.transport_running());
        shared.release();
    }

    /// A suspended node has no native node to replace; it must stay
    /// suspended and come up on the new binding when resumed.
    #[test]
    fn a_suspended_node_takes_the_binding_when_it_resumes() {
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

        shared.rebind(None).expect("rebind while suspended");
        assert!(!node.transport_running());
        node.resume_transport().expect("resumes");
        assert!(node.transport_running());
        shared.release();
    }
}
