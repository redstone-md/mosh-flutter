//! How a call path keeps opening a leg Moss refuses (MOSH-192). A node that
//! just started or woke knows no onion relay until adverts reach it, which
//! took up to a minute and a half on the live network, so a refusal is not
//! the end of the call: the leg opens again after a pause for as long as
//! the call lasts, and the path counts as failed only once the refusals
//! have lasted a real window.

use std::time::{Duration, Instant};

use super::path::Leg;

/// How long a refused leg waits before it opens again.
pub(crate) const RETRY_EVERY: Duration = Duration::from_secs(5);
/// How long a leg may keep being refused before the path counts as failed
/// and the user is asked to go direct.
pub(crate) const GIVE_UP_AFTER: Duration = Duration::from_secs(90);

/// The refusals of one leg since it last opened or started over.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Tries {
    first: Option<Instant>,
    /// When the leg was last refused; it opens again [`RETRY_EVERY`] later.
    last: Option<Instant>,
    /// The refusals lasted [`GIVE_UP_AFTER`]. Kept while the leg opens
    /// again, so the path stays failed until one of them opens.
    gave_up: bool,
}

impl Tries {
    /// Whether `leg` opens now: it never did, or it was refused long enough
    /// ago.
    pub(super) fn opens<T>(&self, leg: &Leg<T>, now: Instant) -> bool {
        match leg {
            Leg::Idle => true,
            Leg::Failed => self
                .last
                .is_none_or(|at| now.saturating_duration_since(at) >= RETRY_EVERY),
            Leg::Opening | Leg::Ready(_) => false,
        }
    }

    pub(super) fn gave_up(&self) -> bool {
        self.gave_up
    }

    /// Moss refused the leg at `now`.
    pub(super) fn refused(&mut self, now: Instant) {
        let first = *self.first.get_or_insert(now);
        self.last = Some(now);
        self.gave_up |= now.saturating_duration_since(first) >= GIVE_UP_AFTER;
    }

    /// The open leg broke at `now`: it opens again at once, and the break
    /// counts toward the window like a refusal.
    pub(super) fn broke(&mut self, now: Instant) {
        self.refused(now);
        self.last = None;
    }

    /// Nothing can ever open the leg.
    pub(super) fn give_up(&mut self) {
        self.gave_up = true;
    }
}
