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
        self.due_at(Instant::now(), Self::peers())
    }

    /// The node's peer revision. Read it before a send and hand it to
    /// [`Self::attempted`], so a peer that connects while the frame is on its
    /// way still makes the frame due again.
    pub(super) fn peers() -> u64 {
        crate::moss_ffi::connected_peer_revision()
    }

    /// Note an attempt started with the node's peers at `peers` and whether
    /// the topic had anyone to `reach`.
    pub(super) fn attempted(&mut self, reached: bool, peers: u64) {
        self.attempted_at(reached, Instant::now(), peers);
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
