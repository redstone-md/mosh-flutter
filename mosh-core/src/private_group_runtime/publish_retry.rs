//! The cadence of a control frame published again until a member has it.

use std::time::{Duration, Instant};

/// When to publish again a control frame that some member has to be handed.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct PublishRetry {
    next: Option<Instant>,
    attempts: u8,
    last_attempt: Option<Instant>,
    peer_revision: u64,
}

impl PublishRetry {
    /// Whether the wait is over, or the peers changed since the last attempt.
    pub(super) fn due(&self) -> bool {
        self.due_at(Instant::now(), crate::moss_ffi::connected_peer_revision())
    }

    /// Note an attempt and whether the topic had anyone to `reach`.
    pub(super) fn attempted(&mut self, reached: bool) {
        self.attempted_at(
            reached,
            Instant::now(),
            crate::moss_ffi::connected_peer_revision(),
        );
    }

    /// [`Self::due`] at `now`, with the node's peers at `peer_revision`.
    fn due_at(&self, now: Instant, peer_revision: u64) -> bool {
        let route_changed = self.peer_revision != peer_revision
            && self
                .last_attempt
                .is_none_or(|last| now.duration_since(last).as_secs() >= 3);
        route_changed || self.next.is_none_or(|at| now >= at)
    }

    /// [`Self::attempted`] at `now`, with the node's peers at `peer_revision`.
    fn attempted_at(&mut self, reached: bool, now: Instant, peer_revision: u64) {
        // An empty topic is a discovery wait, not a delivered attempt.
        // Probe it at most once per three seconds without escalating to a
        // minute-long retry after the first subscribers finally appear.
        let delay = if reached {
            let delay = (3u64 << self.attempts.min(5)).min(60);
            self.attempts = self.attempts.saturating_add(1);
            delay
        } else {
            self.attempts = 0;
            3
        };
        self.last_attempt = Some(now);
        self.peer_revision = peer_revision;
        self.next = Some(now + Duration::from_secs(delay));
    }
}

#[cfg(test)]
#[path = "publish_retry_tests.rs"]
mod tests;
