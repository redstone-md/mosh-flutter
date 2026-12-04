//! Onion relay facade: the desktop owner's consent to relay other people's
//! onion traffic (MOSH-176). Off until the owner turns it on; a phone never
//! relays, whatever it is asked.

use crate::api::shared_runtime::{built_shared_node, resolved_data_dir};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::onion_relay::{self, OnionRelay, ON_PHONE};

/// Whether this installation relays. Read from the saved consent, so it
/// answers before the node is up.
pub fn onion_relay_enabled() -> bool {
    onion_relay::load(&resolved_data_dir(), ON_PHONE).enabled()
}

/// Relay or stop, now and on every later start. Refused on a phone. A
/// failure leaves the running node and the saved consent as they were.
pub fn set_onion_relay_enabled(enabled: bool) -> Result<(), String> {
    let relay = OnionRelay::consent(enabled, ON_PHONE).map_err(|error| error.to_string())?;
    let dir = resolved_data_dir();
    let previous = onion_relay::load(&dir, ON_PHONE);
    let node = built_shared_node();
    if let Some(node) = &node {
        node.set_onion_relay(relay)
            .map_err(|error| error.to_string())?;
    }
    onion_relay::save(&dir, relay).map_err(|error| {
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

    #[test]
    fn a_desktop_turns_relaying_on_and_off() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        set_onion_relay_enabled(true).unwrap();
        assert!(onion_relay_enabled());
        set_onion_relay_enabled(false).unwrap();
        assert!(!onion_relay_enabled());
    }
}
