//! The shared node carries the owner's relay consent (MOSH-176).
use super::*;

impl SharedMossNode {
    /// Give the running node the consent now, and every node born later at
    /// birth. A node that refuses keeps the previous consent everywhere, so
    /// the caller can report the failure without anything having changed.
    pub(crate) fn set_onion_relay(&self, relay: OnionRelay) -> Result<(), MossFfiError> {
        let mut state = self.lock();
        if let Some(node) = &state.node {
            node.set_onion_relay(relay)?;
        }
        state.onion_relay = relay;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::private_group_runtime::test_store::open_test_store;
    use crate::test_temp_directory::TempDirectory;

    fn relays_from_birth(node: &MossNode) -> bool {
        let config: serde_json::Value = serde_json::from_str(node.birth_config()).unwrap();
        config["onion_relay"]["enabled"] == true
    }

    #[test]
    fn consent_reaches_the_running_node_and_the_next_one() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let directory = TempDirectory::new("shared-node-onion-relay");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let _identity = crate::account_key::replace_test_keystore(Some(store));
        let shared = SharedMossNode::new(Arc::new(MossFfiRuntime::load_default().unwrap()));

        let node = shared.acquire(0, None).unwrap();
        assert!(!relays_from_birth(&node));
        let consent = OnionRelay::consent(true, false).unwrap();
        shared.set_onion_relay(consent).unwrap();
        drop(node);
        shared.release();

        let reborn = shared.acquire(0, None).unwrap();
        assert!(relays_from_birth(&reborn));
        drop(reborn);
        shared.release();
    }

    /// Resuming re-creates the native node from its birth config, which
    /// predates a consent given while it ran.
    #[test]
    fn a_resumed_node_is_given_the_consent_again() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let directory = TempDirectory::new("shared-node-onion-resume");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let _identity = crate::account_key::replace_test_keystore(Some(store));
        let mut moss = MossFfiRuntime::load_default().unwrap();
        moss.record_onion_relay();
        let shared = SharedMossNode::new(Arc::new(moss));

        let node = shared.acquire(0, None).unwrap();
        shared
            .set_onion_relay(OnionRelay::consent(true, false).unwrap())
            .unwrap();
        node.suspend_transport().unwrap();
        node.resume_transport().unwrap();
        assert_eq!(crate::moss_ffi::take_onion_relay_calls(), [true, true]);
        drop(node);
        shared.release();
    }
}
