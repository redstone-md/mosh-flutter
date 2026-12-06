//! Peer streams on the test net: one frame at a time to one account.
use super::*;

impl NetState {
    /// A stream frame lands on the far end under the reserved stream
    /// channel, framed, exactly the way the moss stream callback files it.
    /// A drop rule sees the channel inside the frame.
    pub(super) fn send_stream(
        &mut self,
        from: &str,
        peer: &AccountId,
        payload: &[u8],
    ) -> Result<(), String> {
        let link = self.link_to(from, peer);
        let reachable = link.is_some_and(|link| link.visible_reach() != PeerTransport::None);
        let dropped = link
            .and_then(|link| link.drop_if.as_ref())
            .zip(crate::stream_transport::framed_message(payload))
            .is_some_and(|(rule, frame)| rule(&frame.channel, &frame.payload));
        let Some(endpoint) = self.endpoints.get_mut(from) else {
            return Err("no such endpoint".to_string());
        };
        endpoint.stream_attempts += 1;
        let sender = stream_inbox_channel(&endpoint.node);
        if endpoint.fail_streams || !reachable {
            return Err("stream refused".to_string());
        }
        if dropped {
            return Ok(());
        }
        if let Some(target) = self.endpoints.get_mut(peer.as_str()) {
            target.inbox.push(MossReceivedMessage {
                channel: sender,
                payload: payload.to_vec(),
            });
        }
        Ok(())
    }
}
