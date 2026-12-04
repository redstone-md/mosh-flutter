//! Onion routes. Only the relay consent is wired so far; opening and sending
//! on a route belongs to the call path (MOSH-179).
use super::*;
use crate::onion_relay::OnionRelay;

impl MossNode {
    /// Relay others' onion traffic, or stop. Moss re-announces the consent at
    /// once, and a node resumed after suspension is given it again.
    pub(crate) fn set_onion_relay(&self, relay: OnionRelay) -> Result<(), MossFfiError> {
        let operation = self
            .runtime
            .set_onion_relay
            .ok_or_else(|| MossFfiError::Symbol("Moss_SetOnionRelay".into()))?;
        self.register(
            // SAFETY: the pinned ABI takes the handle, consent 0/1 and a
            // budget, where 0 keeps the Moss default.
            |handle| {
                check_code("set_onion_relay", unsafe {
                    operation(handle, i32::from(relay.enabled()), 0)
                })
            },
            |r| r.onion_relay = Some(relay),
        )
    }

    /// The config JSON this node was initialized with.
    #[cfg(test)]
    pub(crate) fn birth_config(&self) -> &str {
        &self.config_json
    }
}
