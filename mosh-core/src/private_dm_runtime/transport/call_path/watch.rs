//! What reaches a call from its peer (MOSH-191). A relay can take a route
//! and then drop what crosses it, which Moss never reports, so a call would
//! stay silent for good. Every call packet from the peer counts, and ICE
//! and RTCP keep sending with microphone and camera off.
//!
//! Only the side that hears nothing acts, and only on what ends its inbound
//! path: it opens a new rendezvous away from the peer's and tells it, once
//! per silence. Its route stays as it is, so the peer keeps hearing it,
//! until the peer routes to the new rendezvous with fresh relays: its first
//! packet can only arrive there, and then this side's route starts there
//! too, as the peer now takes packets only from the new rendezvous. Still
//! silent [`FIRST_PACKET_WITHIN`] after the renewal, the path counts as
//! failed for as long as it stays so.
//!
//! The new rendezvous waits at the same relay, this node's guard, unless no
//! call retired one for [`RETIRE_EVERY`]: that relay sees this node's
//! address, and a contact that stays silent on purpose must not walk the
//! guard onto a relay it runs.

use std::time::{Duration, Instant};

use super::path::{Leg, Path};
use super::paths::ANNOUNCE_EVERY;
use super::tries::RETRY_EVERY;
use super::ROUTE_TIMEOUT;

/// The longest gap between the packets a call with microphone and camera
/// off sends, measured on two native engines (ADR 0044).
const QUIET_GAP: Duration = Duration::from_millis(2_520);
/// How long the peer's packets may stop: three of a quiet call's longest
/// gaps.
pub(crate) const SILENT_AFTER: Duration = Duration::from_millis(3 * QUIET_GAP.as_millis() as u64);
/// How long the peer's first packet may take once this side's media
/// started, its rendezvous was renewed, or its route turned to the peer's
/// new one: the peer opens its route within [`ROUTE_TIMEOUT`], or after a
/// refusal once more [`RETRY_EVERY`] later, and [`ANNOUNCE_EVERY`] covers
/// telling it over Tor.
pub(crate) const FIRST_PACKET_WITHIN: Duration = Duration::from_secs(
    ANNOUNCE_EVERY.as_secs()
        + ROUTE_TIMEOUT.as_secs()
        + RETRY_EVERY.as_secs()
        + ROUTE_TIMEOUT.as_secs(),
);
/// How long the peer's packets must arrive without a gap before a call
/// renews its rendezvous again.
pub(crate) const REFILL_AFTER: Duration = Duration::from_secs(60);
/// How often a renewal may retire this node's guard, across all calls.
pub(crate) const RETIRE_EVERY: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Watch {
    /// This side sent nothing over the onion: the call's media has not
    /// started, so nothing is expected.
    #[default]
    Unsent,
    /// The peer's first packet is due, counted from then.
    Awaiting(Instant),
    /// The peer's packets arrive without a gap since the first instant,
    /// the last at the second.
    Heard(Instant, Instant),
    /// Nothing came for too long.
    Silent,
}

impl Watch {
    /// The peer's next packet is due within [`FIRST_PACKET_WITHIN`] of
    /// `now`, once the call's media started.
    pub(super) fn expect(&mut self, now: Instant) {
        if *self != Self::Unsent {
            *self = Self::Awaiting(now);
        }
    }

    /// The call's packets were drained at `now`, the peer's among them when
    /// `arrived`. Answers how long they have arrived without a gap, while
    /// they do.
    fn drained(&mut self, arrived: bool, now: Instant) -> Option<Duration> {
        let waited = |since: Instant, limit| now.saturating_duration_since(since) > limit;
        *self = match (*self, arrived) {
            (Self::Heard(since, _), true) => Self::Heard(since, now),
            (_, true) => Self::Heard(now, now),
            (Self::Awaiting(since), false) if waited(since, FIRST_PACKET_WITHIN) => Self::Silent,
            (Self::Heard(_, last), false) if waited(last, SILENT_AFTER) => Self::Silent,
            (watch, false) => watch,
        };
        match *self {
            Self::Heard(since, _) if arrived => Some(now.saturating_duration_since(since)),
            _ => None,
        }
    }

    pub(super) fn heard(self) -> bool {
        matches!(self, Self::Heard(..))
    }
}

impl Path {
    /// This side sent a packet over the onion at `now`.
    pub(super) fn sent_onion(&mut self, now: Instant) {
        if self.watch == Watch::Unsent {
            self.watch = Watch::Awaiting(now);
        }
    }

    /// The call's packets were drained at `now`, the peer's among them when
    /// `arrived`. Once they reach a renewed rendezvous, the route starts
    /// there too.
    pub(super) fn drained(&mut self, arrived: bool, now: Instant) {
        if !self.over_onion() {
            return;
        }
        if let Some(carried) = self.watch.drained(arrived, now) {
            self.renewed &= carried < REFILL_AFTER;
        }
        let moved = match (&self.local, &self.route) {
            (Leg::Ready(local), Leg::Ready(route)) => *local != route.from,
            _ => false,
        };
        if arrived && moved {
            self.restart_route();
        }
    }

    /// Whether to renew this side's rendezvous: nothing arrives from the
    /// peer, and this silence renewed nothing yet.
    pub(super) fn renews_local(&self) -> bool {
        self.watch == Watch::Silent && !self.renewed && matches!(self.local, Leg::Ready(_))
    }

    /// The rendezvous is renewed at `now`: the peer's first packet there is
    /// due.
    pub(super) fn renew(&mut self, now: Instant) {
        self.renewed = true;
        self.local = Leg::Opening;
        self.watch.expect(now);
    }

    /// The renewal brought nothing either: the path fails while that lasts.
    pub(super) fn silent_after_renewal(&self) -> bool {
        self.renewed && self.watch == Watch::Silent
    }
}
