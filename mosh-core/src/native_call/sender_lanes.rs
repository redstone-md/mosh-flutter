//! What the sender holds and drops per lane, so a field log tells which
//! media starves and why instead of one total.
use serde::Serialize;

/// Why the sender dropped a packet before Moss carried it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// It waited past the queue deadline, the carrier's budget being spent.
    Aged,
    /// Its lane was full, so the oldest packet made room for it.
    Full,
    /// Larger than the anonymous route carries.
    TooLarge,
    /// The transport refused it for any other reason.
    Refused,
}

/// One lane's queue depth and its drops by cause since the call started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Lane {
    pub queued: usize,
    pub aged: u64,
    pub full: u64,
    pub too_large: u64,
    pub refused: u64,
}

impl Lane {
    fn dropped(&self) -> u64 {
        self.aged + self.full + self.too_large + self.refused
    }
}

/// The sender's two lanes. `audio` is the priority lane, which also carries
/// control packets; `video` yields to it within the carrier's budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Lanes {
    pub audio: Lane,
    pub video: Lane,
}

impl Lanes {
    /// Counts one dropped packet of the lane `priority` names.
    pub fn count(&mut self, priority: bool, cause: Cause) {
        let lane = if priority {
            &mut self.audio
        } else {
            &mut self.video
        };
        let counter = match cause {
            Cause::Aged => &mut lane.aged,
            Cause::Full => &mut lane.full,
            Cause::TooLarge => &mut lane.too_large,
            Cause::Refused => &mut lane.refused,
        };
        *counter = counter.saturating_add(1);
    }

    /// Every packet dropped in either lane.
    pub fn dropped(&self) -> u64 {
        self.audio.dropped() + self.video.dropped()
    }
}
