//! Call media between two installations (MOSH-179): packets directed at one
//! account, outside any room. Only a transport that runs a Moss node carries
//! them; [`super::DmTransport::call_packets`] reaches it, and the methods on
//! `dyn DmTransport` below answer for a transport without them.
use std::sync::Arc;

use super::{CallOnion, DmTransport};
use crate::account_id::AccountId;
use crate::moss_ffi::MossReceivedMessage;

const NO_CALL_PACKETS: &str = "transport has no directed call packets";

pub trait CallPackets {
    /// Starts taking call packets, before the first call.
    fn enable_call_packets(&self) -> Result<(), String>;

    fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String>;

    /// Call packets that arrived since the last call, each on the packet
    /// channel of the account that sent it.
    fn drain_call_packets(&self) -> Vec<MossReceivedMessage>;

    /// The Moss onion for calls, when this transport runs a node.
    fn call_onion(&self) -> Option<Arc<dyn CallOnion>> {
        None
    }
}

/// Call packets as a transport without them answers: it refuses to carry
/// any and has none to drain.
impl dyn DmTransport + '_ {
    pub fn enable_call_packets(&self) -> Result<(), String> {
        self.call_packets()
            .ok_or(NO_CALL_PACKETS)?
            .enable_call_packets()
    }

    pub fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        self.call_packets()
            .ok_or(NO_CALL_PACKETS)?
            .send_call_packet(peer, packet)
    }

    pub fn drain_call_packets(&self) -> Vec<MossReceivedMessage> {
        self.call_packets()
            .map(CallPackets::drain_call_packets)
            .unwrap_or_default()
    }

    pub fn call_onion(&self) -> Option<Arc<dyn CallOnion>> {
        self.call_packets()?.call_onion()
    }
}
