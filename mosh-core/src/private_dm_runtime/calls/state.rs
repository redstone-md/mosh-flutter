//! Per-session call state. Owned by `PrivateDmRuntime`; one instance per
//! private-DM session. A pure state machine: media runs in the native call
//! engine (`native_call`), which reads the phase from here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallDirection {
    Caller,
    Callee,
}

impl CallDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            CallDirection::Caller => "caller",
            CallDirection::Callee => "callee",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    Outgoing,
    Ringing,
    Accepting,
    Active,
}

/// An unanswered incoming call ends after this with a `no_answer` decline,
/// whether or not Flutter is attached.
pub(crate) const INCOMING_RING_MS: u64 = 30_000;
/// The caller rings longer, so the callee's "no_answer" decline reaches it
/// before it gives up on its own.
pub(crate) const OUTGOING_RING_MS: u64 = 45_000;

impl CallPhase {
    /// How long this side rings, counted from the first offer (from the
    /// answer while accepting); none once active.
    pub fn ring_budget_ms(self) -> Option<u64> {
        match self {
            CallPhase::Outgoing => Some(OUTGOING_RING_MS),
            CallPhase::Ringing | CallPhase::Accepting => Some(INCOMING_RING_MS),
            CallPhase::Active => None,
        }
    }
}

pub struct CallState {
    pub call_id: String,
    pub direction: CallDirection,
    pub phase: CallPhase,
    /// Unix millis the call entered `Active`, set when both sides have agreed.
    pub started_at_ms: u64,
    /// Counterparty device id captured on offer/accept.
    pub remote_device: String,
    /// Authenticated MLS caller and selected receiving leaf identities.
    pub caller_signer: String,
    pub selected_signer: Option<String>,
    /// The other device's account, once an authenticated control named it.
    pub remote_peer: Option<crate::account_id::AccountId>,
    /// The replaced outgoing call, so an already displayed cancel remains valid.
    pub merged_call_id: Option<String>,
    /// Local ring deadline starts with the caller's first offer or the callee's
    /// first authenticated receipt, and again at the callee's answer.
    /// Retransmits never extend that deadline.
    pub offer_first_ms: u64,
    pub offer_last_ms: u64,
    pub(crate) native_controls: std::collections::VecDeque<crate::native_call::types::Signal>,
    pub(crate) native_camera_sequence: u64,
    /// A receiving device refused this outgoing call because its media engine
    /// speaks another protocol. Others may still answer; if none does, the
    /// call ends asking to update Mosh rather than as unanswered.
    pub(crate) refused_by_other_engine: bool,
}

impl std::fmt::Debug for CallState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallState")
            .field("call_id", &self.call_id)
            .field("direction", &self.direction)
            .field("phase", &self.phase)
            .field("selected_signer", &self.selected_signer)
            .finish_non_exhaustive()
    }
}

impl CallState {
    pub fn outgoing(call_id: String, remote_device: String) -> Self {
        Self {
            call_id,
            direction: CallDirection::Caller,
            phase: CallPhase::Outgoing,
            started_at_ms: 0,
            remote_device,
            caller_signer: String::new(),
            selected_signer: None,
            remote_peer: None,
            merged_call_id: None,
            offer_first_ms: 0,
            offer_last_ms: 0,
            native_controls: Default::default(),
            native_camera_sequence: 0,
            refused_by_other_engine: false,
        }
    }

    pub fn ringing(call_id: String, remote_device: String) -> Self {
        Self {
            call_id,
            direction: CallDirection::Callee,
            phase: CallPhase::Ringing,
            started_at_ms: 0,
            remote_device,
            caller_signer: String::new(),
            selected_signer: None,
            remote_peer: None,
            merged_call_id: None,
            offer_first_ms: 0,
            offer_last_ms: 0,
            native_controls: Default::default(),
            native_camera_sequence: 0,
            refused_by_other_engine: false,
        }
    }

    /// The callee answered. Waiting for the caller's selection gets a fresh
    /// budget instead of what was left of the ring; a repeated answer does
    /// not extend it again.
    pub fn accept(&mut self, now_ms: u64) {
        if self.phase == CallPhase::Ringing {
            self.offer_first_ms = now_ms;
        }
        self.phase = CallPhase::Accepting;
        self.mark_offer_sent(now_ms);
    }

    /// When this side stops ringing; `None` once the call is active.
    pub(crate) fn ring_deadline_ms(&self) -> Option<u64> {
        self.phase
            .ring_budget_ms()
            .map(|budget| self.offer_first_ms.saturating_add(budget))
    }

    pub fn become_active(&mut self, now_ms: u64) {
        self.phase = CallPhase::Active;
        self.started_at_ms = now_ms;
    }

    pub(crate) fn matches_id(&self, id: &str) -> bool {
        self.call_id == id || self.merged_call_id.as_deref() == Some(id)
    }

    pub(crate) fn presentation_alias(&self) -> Option<String> {
        (self.direction == CallDirection::Callee)
            .then(|| self.merged_call_id.clone())
            .flatten()
    }

    /// Stamp the first sent or received offer, then retain that ring deadline
    /// across retransmissions. Incoming expiry does not depend on a Flutter UI.
    pub fn mark_offer_sent(&mut self, now_ms: u64) {
        if self.offer_first_ms == 0 {
            self.offer_first_ms = now_ms;
        }
        self.offer_last_ms = now_ms;
    }

    /// Call-log classification: a call that never reached `Active` is "missed",
    /// regardless of who hung up or why; only an answered call is "completed".
    pub fn end_kind(&self) -> &'static str {
        if self.phase != CallPhase::Active {
            "missed"
        } else {
            "completed"
        }
    }

    pub fn duration_ms(&self, now_ms: u64) -> u64 {
        if self.started_at_ms == 0 || now_ms < self.started_at_ms {
            0
        } else {
            now_ms - self.started_at_ms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_kind_is_missed_until_active_regardless_of_reason() {
        // A call that never reached Active is "missed" however it ends — a peer
        // hangup ("hangup") of an unanswered call must not log as "completed".
        let mut ringing = CallState::ringing("c".into(), "peer".into());
        assert_eq!(ringing.end_kind(), "missed");
        let mut outgoing = CallState::outgoing("c".into(), "peer".into());
        assert_eq!(outgoing.end_kind(), "missed");

        ringing.become_active(1_000);
        outgoing.become_active(1_000);
        assert_eq!(ringing.end_kind(), "completed");
        assert_eq!(outgoing.end_kind(), "completed");
    }

    #[test]
    fn duration_ms_anchors_on_started_at() {
        let mut call = CallState::outgoing("c".into(), "peer".into());
        assert_eq!(call.duration_ms(5_000), 0);
        call.become_active(2_000);
        assert_eq!(call.duration_ms(5_000), 3_000);
    }
}
