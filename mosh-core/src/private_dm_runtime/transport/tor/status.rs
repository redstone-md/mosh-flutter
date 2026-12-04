//! Whether Tor works on this installation, as the UI reads it.

use flutter_rust_bridge::frb;
use serde::Serialize;

#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TorPhase {
    /// Not running: nothing has needed Tor yet, or the phone is in the
    /// background.
    Idle,
    /// Bootstrapping: anonymous chats wait.
    Starting,
    /// Connected to the Tor network.
    Running,
    /// Tor could not start, or did not reach the network in time.
    Failed,
}

/// `failure` says why when the phase is `Failed`.
#[frb(non_opaque)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TorStatus {
    pub phase: TorPhase,
    pub failure: Option<String>,
}

impl TorStatus {
    pub(crate) fn of(phase: TorPhase) -> Self {
        Self {
            phase,
            failure: None,
        }
    }

    pub(crate) fn failed(reason: String) -> Self {
        Self {
            phase: TorPhase::Failed,
            failure: Some(reason),
        }
    }
}

impl std::fmt::Display for TorStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.phase, &self.failure) {
            (TorPhase::Failed, Some(reason)) => write!(formatter, "tor failed: {reason}"),
            (phase, _) => write!(formatter, "tor is {phase:?}"),
        }
    }
}
