//! Whether the counterpart is still there, and what the field log says
//! about it. A slow or flapping Connect is diagnosed from these lines: when
//! the path appeared, when it changed, and how long the silence was that
//! took Connected away.

use super::*;

impl PrivateDmSession {
    /// Stamp the proof drained since the last tick, and admit the
    /// counterpart is gone once nothing authenticated arrived for the whole
    /// lost window. Moss's peer table plays no part: gossip carries a chat
    /// through other peers while moss lists no row for the counterpart, and a
    /// failed mesh report says nothing about the counterpart at all.
    pub(super) fn pump_liveness(&mut self, now_ms: u64, lost_window_ms: u64) {
        if std::mem::take(&mut self.authenticated_since_tick) {
            self.last_authenticated_rx_ms = self.last_authenticated_rx_ms.max(now_ms);
            self.redial_heard_counterpart();
        }
        let silent_for = now_ms.saturating_sub(self.last_authenticated_rx_ms);
        if self.state == DmSessionState::Connected && silent_for >= lost_window_ms {
            self.state = next_state(self.state, SessionEvent::CounterpartLost);
            self.recovery_hello_delay_ms = Some(HANDSHAKE_RESEND_MS);
            self.last_hello_send_ms = 0;
            dlog::write(
                LogLevel::Warn,
                kinds::HANDSHAKE,
                &self.session_id,
                &format!(
                    "session lost: no authenticated frame for {silent_for}ms (reach {:?})",
                    self.reach()
                ),
            );
        }
    }

    /// The counterpart was heard while no path leads to it: it is back, a
    /// phone from the background for one, so every device asked for is
    /// dialled now instead of when a backoff of up to a minute runs out.
    fn redial_heard_counterpart(&self) {
        if self.reach() != PeerTransport::None {
            return;
        }
        let devices = self.device_connect_requested.iter();
        for peer in self.connect_requested_for.iter().chain(devices) {
            self.transport.peer_heard(peer);
        }
    }

    /// Log the path to the counterpart whenever it changes: the first one
    /// found after a start is when discovery finished, and a flip between
    /// direct, relayed and none explains a Connected that comes and goes.
    ///
    /// Use the runtime pass's mesh report: a failed one says nothing about the
    /// counterpart, and a second read could land on a restart the first
    /// missed, logging a lost path and a recovery that never happened.
    pub(super) fn pump_reach_log(&mut self, info: Option<&MeshInfo>) {
        let Some(info) = info else {
            return;
        };
        let reach = self.reach_in(info);
        if reach == self.logged_reach {
            return;
        }
        if reach != PeerTransport::None {
            self.wake_presence_retry();
        }
        dlog::write(
            LogLevel::Info,
            kinds::CONNECT,
            &self.session_id,
            &format!("peer reach {:?} -> {reach:?}", self.logged_reach),
        );
        self.logged_reach = reach;
    }
}

/// What moved a session's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionEvent {
    /// The counterpart's KeyPackage or Welcome arrived.
    HandshakeFrame,
    /// A frame that MLS-decrypted, so only the counterpart can have sent it.
    AuthenticatedFrame,
    /// The counterpart stayed out of the transport's reachable set for the
    /// whole lost window.
    CounterpartLost,
}

/// The session state machine. `Connected` is only ever reached on evidence
/// from the other side, and only ever left when that side goes away.
pub(super) fn next_state(current: DmSessionState, event: SessionEvent) -> DmSessionState {
    match (current, event) {
        (DmSessionState::Pending, SessionEvent::HandshakeFrame) => DmSessionState::Handshaking,
        (_, SessionEvent::AuthenticatedFrame) => DmSessionState::Connected,
        (DmSessionState::Connected, SessionEvent::CounterpartLost) => DmSessionState::Handshaking,
        (other, _) => other,
    }
}
