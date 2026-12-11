//! Whether Tor works on this installation, as the UI reads it and as a
//! user that needs Tor now waits for it.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

use flutter_rust_bridge::frb;
use serde::Serialize;

use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

#[frb(non_opaque)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TorPhase {
    /// Not running: nothing has needed Tor yet, or the phone is in the
    /// background with no room that only Tor reaches.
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

/// The status as last reported, for readers and for those waiting out a
/// start.
pub(super) struct Reported {
    status: Mutex<TorStatus>,
    changed: Condvar,
}

impl Reported {
    pub(super) fn new() -> Self {
        Self {
            status: Mutex::new(TorStatus::of(TorPhase::Idle)),
            changed: Condvar::new(),
        }
    }

    /// Records `status` and writes a change of it to the field log.
    pub(super) fn set(&self, status: TorStatus) {
        // Written under the lock, so lines keep the order of the changes.
        let mut current = super::lock(&self.status);
        let previous = std::mem::replace(&mut *current, status.clone());
        self.changed.notify_all();
        if previous == status {
            return;
        }
        // A start that keeps failing cycles Starting and Failed, so those fold
        // their repeats; reaching Running or Idle is always written, so the
        // log never ends on a stale phase.
        let line = status.to_string();
        match status.phase {
            TorPhase::Failed => dlog::write_repeating(LogLevel::Warn, kinds::NETWORK, "tor", &line),
            TorPhase::Starting => {
                dlog::write_repeating(LogLevel::Info, kinds::NETWORK, "tor", &line)
            }
            _ => dlog::write(LogLevel::Info, kinds::NETWORK, "tor", &line),
        }
    }

    pub(super) fn get(&self) -> TorStatus {
        super::lock(&self.status).clone()
    }

    /// Waits out a start for at most `limit`: fine once Tor runs, else why
    /// it does not.
    pub(super) fn running_within(&self, limit: Duration) -> Result<(), String> {
        let status = super::lock(&self.status);
        let (status, _) = self
            .changed
            .wait_timeout_while(status, limit, |status| status.phase == TorPhase::Starting)
            .unwrap_or_else(|error| error.into_inner());
        match status.phase {
            TorPhase::Running => Ok(()),
            TorPhase::Starting => Err("tor is still starting".to_string()),
            _ => Err(status.to_string()),
        }
    }
}
