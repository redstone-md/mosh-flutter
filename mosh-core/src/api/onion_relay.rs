//! Onion relay facade: the desktop owner's consent to relay other people's
//! onion traffic (MOSH-176). Off until the owner turns it on; a phone never
//! relays, whatever it is asked.

use std::path::Path;

use crate::api::shared_runtime::{built_shared_node, resolved_data_dir};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::onion_relay::{self, OnionRelay, ON_PHONE};
use crate::shared_node::SharedMossNode;

/// Whether this installation relays. Read from the saved consent, so it
/// answers before the node is up.
pub fn onion_relay_enabled() -> bool {
    onion_relay::load(&resolved_data_dir(), ON_PHONE).enabled()
}

/// Relay or stop, now and on every later start. Refused on a phone. A
/// failure leaves the running node and the saved consent as they were.
pub fn set_onion_relay_enabled(enabled: bool) -> Result<(), String> {
    let relay = OnionRelay::consent(enabled, ON_PHONE).map_err(|error| error.to_string())?;
    change_consent(&resolved_data_dir(), built_shared_node().as_deref(), relay)
}

/// Apply to the node first, so a node that refuses leaves nothing saved, and
/// take it back from the node when the consent cannot be saved.
fn change_consent(
    dir: &Path,
    node: Option<&SharedMossNode>,
    relay: OnionRelay,
) -> Result<(), String> {
    let previous = onion_relay::load(dir, ON_PHONE);
    if let Some(node) = node {
        node.set_onion_relay(relay)
            .map_err(|error| error.to_string())?;
    }
    onion_relay::save(dir, relay).map_err(|error| {
        if let Some(Err(revert)) = node.map(|node| node.set_onion_relay(previous)) {
            dlog::write(
                LogLevel::Warn,
                kinds::CONNECT,
                "onion-relay",
                &format!("consent not saved and the node kept it: {revert}"),
            );
        }
        error.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moss_ffi::{take_onion_relay_calls, MossFfiRuntime, MOSS_TEST_LOCK};
    use crate::test_temp_directory::TempDirectory;
    use std::sync::Arc;

    fn on() -> OnionRelay {
        OnionRelay::consent(true, false).unwrap()
    }

    #[test]
    fn a_desktop_turns_relaying_on_and_off() {
        let _lock = MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let directory = TempDirectory::new("onion-relay-facade");
        change_consent(directory.path(), None, on()).unwrap();
        assert!(onion_relay::load(directory.path(), false).enabled());
        change_consent(directory.path(), None, OnionRelay::OFF).unwrap();
        assert!(!onion_relay::load(directory.path(), false).enabled());
    }

    #[test]
    fn a_consent_that_cannot_be_saved_is_taken_back_from_the_node() {
        let _lock = MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let directory = TempDirectory::new("onion-relay-unsaved");
        let not_a_dir = directory.path().join("file");
        std::fs::write(&not_a_dir, b"").unwrap();
        let mut moss = MossFfiRuntime::load_default().unwrap();
        moss.record_onion_relay();
        let shared = SharedMossNode::new(Arc::new(moss));
        let _node = shared.acquire(0, None).unwrap();

        assert!(change_consent(&not_a_dir, Some(&shared), on()).is_err());
        assert_eq!(take_onion_relay_calls(), [true, false]);
        shared.release();
    }
}
