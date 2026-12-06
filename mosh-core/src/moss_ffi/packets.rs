//! Directed packets use Moss's direct/relay routing, independent of room publication.

use super::*;

/// Synthetic inbox channels retain the callback's claimed sender key.
/// Authenticate application controls separately; this is not an identity proof.
pub const PACKET_INBOX_CHANNEL_PREFIX: &str = "moss-packet:";

impl MossNode {
    /// Register the directed packet sink without replacing Moss stream handlers.
    pub fn set_packet_callback(&self) -> Result<(), MossFfiError> {
        let register = self
            .runtime
            .set_packet_callback
            .ok_or_else(|| MossFfiError::Symbol("Moss_SetPacketCallback".into()))?;
        // SAFETY: the context-free function has the pinned MossPacketCallback ABI.
        self.register(
            |handle| {
                check_code("set_packet_callback", unsafe {
                    register(handle, Some(on_packet_payload))
                })
            },
            |r| r.packets = true,
        )
    }

    /// Send one opaque packet to the selected Moss peer. Success means admission,
    /// not delivery. The pinned FFI may spend up to five seconds opening a relay.
    pub fn send_to_peer(&self, peer: &str, payload: &[u8]) -> Result<(), MossFfiError> {
        let send = self
            .runtime
            .send_to_peer
            .ok_or_else(|| MossFfiError::Symbol("Moss_SendToPeer".into()))?;
        let peer = c_string(peer)?;
        let handle = self.handle()?;
        let length = i32::try_from(payload.len()).map_err(|_| MossFfiError::Operation {
            name: "send_to_peer",
            code: MOSS_ERR_MESSAGE_TOO_LARGE,
        })?;
        // SAFETY: CString and payload live through the call, which copies the bytes.
        check_code("send_to_peer", unsafe {
            send(*handle, peer.as_ptr(), payload.as_ptr(), length)
        })
    }
}

unsafe extern "C" fn on_packet_payload(sender: *const u8, data: *const u8, length: u32) {
    // The history owner also applies its approved 32-frame/1 MiB queue budget;
    // individual DM/call owners retain tighter frame limits.
    if sender.is_null() || (data.is_null() && length != 0) || length > 1_048_576 {
        return;
    }
    // SAFETY: Moss passes a 32-byte sender key and length bytes, valid for this callback.
    let peer = hex::encode(unsafe { std::slice::from_raw_parts(sender, MOSS_PUBKEY_LEN) });
    let payload = if length == 0 {
        &[][..]
    } else {
        // SAFETY: nonempty native buffers are nonnull and live through this callback.
        unsafe { std::slice::from_raw_parts(data, length as usize) }
    };
    if let Some(message) = crate::stream_transport::directed_message(payload)
        .or_else(|| crate::stream_transport::group_message(payload))
    {
        crate::inbox::deliver(message);
        return;
    }
    if payload.starts_with(crate::conversation::recovery::transport::PREFIX)
        && !crate::api::background::history_execution_allowed()
    {
        return;
    }
    if crate::conversation::recovery::transport::offer(&peer, payload) {
        return;
    }
    crate::inbox::deliver(MossReceivedMessage {
        channel: format!("{PACKET_INBOX_CHANNEL_PREFIX}{peer}"),
        payload: payload.to_vec(),
    });
}
