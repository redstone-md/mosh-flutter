//! Calls through the route policy (MOSH-179): a contact that gets no direct
//! path gets call media over the Moss onion, and a direct call only once
//! both users agreed. "Always anonymous" never offers that.

use std::sync::atomic::Ordering;

use super::{AnonymitySettings, Route, RoutedDmTransport};
use crate::account_id::AccountId;
use crate::moss_ffi::MossReceivedMessage;
use crate::private_dm_runtime::transport::call_path::paths::Facts;
use crate::private_dm_runtime::transport::{
    CallPackets, CallPathControl, CallRoute, NodeAddressing, PathSignal,
};

impl AnonymitySettings {
    /// Anonymous calls run over three relays of distinct operators instead
    /// of two.
    pub fn max_calls(&self) -> bool {
        self.max_calls.load(Ordering::Relaxed)
    }

    /// Takes effect from the next anonymous call.
    pub fn set_max_calls(&self, enabled: bool) {
        self.max_calls.store(enabled, Ordering::Relaxed);
    }
}

impl RoutedDmTransport {
    fn call_facts(&self, peer: &AccountId) -> Facts {
        let always_anonymous = self.settings.always_anonymous();
        Facts {
            anonymous: self.account_route(peer) == Route::Tor,
            max: self.settings.max_calls(),
            may_ask: !always_anonymous,
        }
    }
}

impl CallPathControl for RoutedDmTransport {
    fn step_call(&self, peer: &AccountId) -> Vec<PathSignal> {
        let facts = self.call_facts(peer);
        // A node is told only to whom the user agreed to show it, and never
        // under "always anonymous".
        let local_node = || facts.may_ask.then(|| self.direct.local_address()).flatten();
        self.calls.step(peer, facts, local_node)
    }

    fn receive_call(&self, peer: &AccountId, signal: PathSignal) {
        self.calls.receive(peer, signal, |node| {
            self.direct.learn_address(peer, node);
        });
    }

    fn call_directly(&self, peer: &AccountId) {
        if self.call_facts(peer).may_ask {
            self.calls.agree_direct(peer, |node| {
                self.direct.learn_address(peer, node);
            });
        }
    }

    /// A node the other side saw moves once the call is over, as it does
    /// when trust is taken back (ADR 0059), and the way every node move
    /// goes, so other calls open their rendezvous anew.
    fn end_call(&self, peer: &AccountId) {
        let this = self.this.clone();
        self.calls.end(peer, move || {
            if let Some(this) = this.upgrade() {
                this.rotate_address();
            }
        });
    }

    fn call_route(&self, peer: &AccountId) -> CallRoute {
        self.calls.route(peer, &*self.direct)
    }
}

impl CallPackets for RoutedDmTransport {
    fn enable_call_packets(&self) -> Result<(), String> {
        self.direct.enable_call_packets()
    }

    /// Call media to an anonymous contact goes over the Moss onion, never
    /// direct unless both users agreed (`calls.rs`).
    fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let direct_allowed = self.account_route(peer) == Route::Direct;
        self.calls.send(peer, packet, &*self.direct, direct_allowed)
    }

    /// What arrived also tells each call whether its onion route still
    /// carries the peer's packets (MOSH-191).
    fn drain_call_packets(&self) -> Vec<MossReceivedMessage> {
        let packets = self.direct.drain_call_packets();
        self.calls.drained(&packets);
        packets
    }
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
