//! One phone capture as its platform callbacks report it: the latest frame,
//! a failure, or a system interruption. An interruption (the app went to the
//! background, another app took the camera) is a pause, not a failure; the
//! frame watchdog waits for it to end.
use super::{Captured, Health};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a capture may run before its first frame after starting or
/// resuming.
const FIRST_FRAME: Duration = Duration::from_secs(10);
/// How long a frame may stay the newest.
const NEXT_FRAME: Duration = Duration::from_secs(4);

pub(super) struct Feed {
    /// When the capture started or last resumed.
    since: Instant,
    failed: bool,
    paused: bool,
    sequence: u64,
    frame: Option<Arc<Captured>>,
}

impl Feed {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            failed: false,
            paused: false,
            sequence: 0,
            frame: None,
        }
    }

    /// Whether a frame from the platform is kept.
    pub fn accepting(&self) -> bool {
        !self.failed && !self.paused
    }

    pub fn publish(&mut self, width: u32, height: u32, planes: Vec<u8>, now: Instant) {
        if !self.accepting() {
            return;
        }
        self.sequence += 1;
        self.frame = Some(Arc::new(Captured {
            sequence: self.sequence,
            width,
            height,
            planes,
            received: now,
            source_age_ms: 0,
        }));
    }

    /// The camera stopped delivering for good.
    pub fn fail(&mut self) {
        self.failed = true;
    }

    /// The system interrupted the camera or gave it back. The last frame
    /// goes with the interruption, and a resumed capture gets the startup
    /// allowance again.
    /// Only iOS reports interruptions.
    #[cfg(any(test, target_os = "ios"))]
    pub fn pause(&mut self, paused: bool, now: Instant) {
        if paused {
            self.frame = None;
        } else if self.paused {
            self.since = now;
        }
        self.paused = paused;
    }

    pub fn health(&self, now: Instant) -> Health {
        if self.failed {
            return Health::Failed;
        }
        if self.paused {
            return Health::Paused;
        }
        let silent = self.frame.as_ref().map_or_else(
            || now.saturating_duration_since(self.since) > FIRST_FRAME,
            |frame| now.saturating_duration_since(frame.received) > NEXT_FRAME,
        );
        if silent {
            Health::Failed
        } else {
            Health::Live
        }
    }

    pub fn frame(&self, after: u64) -> Option<Arc<Captured>> {
        self.frame
            .as_ref()
            .filter(|frame| frame.sequence > after)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn an_interrupted_capture_is_paused_however_long_it_stays_silent() {
        let start = Instant::now();
        let mut feed = Feed::new(start);
        feed.publish(2, 2, vec![0; 6], start);
        feed.pause(true, at(start, 1));
        assert_eq!(feed.health(at(start, 600)), Health::Paused);
    }

    #[test]
    fn a_paused_capture_offers_no_frame_and_drops_late_ones() {
        let start = Instant::now();
        let mut feed = Feed::new(start);
        feed.publish(2, 2, vec![0; 6], start);
        feed.pause(true, at(start, 1));
        feed.publish(2, 2, vec![0; 6], at(start, 2));
        assert!(feed.frame(0).is_none());
    }

    #[test]
    fn a_resumed_capture_sends_its_next_frame() {
        let start = Instant::now();
        let mut feed = Feed::new(start);
        feed.publish(2, 2, vec![0; 6], start);
        feed.pause(true, at(start, 1));
        feed.pause(false, at(start, 60));
        assert_eq!(feed.health(at(start, 61)), Health::Live);
        feed.publish(2, 2, vec![0; 6], at(start, 62));
        assert_eq!(feed.frame(1).map(|frame| frame.sequence), Some(2));
        assert_eq!(feed.health(at(start, 63)), Health::Live);
    }

    #[test]
    fn a_resumed_capture_that_sends_nothing_fails_as_at_startup() {
        let start = Instant::now();
        let mut feed = Feed::new(start);
        feed.pause(true, at(start, 1));
        feed.pause(false, at(start, 60));
        assert_eq!(feed.health(at(start, 70)), Health::Live);
        assert_eq!(feed.health(at(start, 71)), Health::Failed);
    }

    #[test]
    fn a_camera_failure_wins_over_a_pause() {
        let start = Instant::now();
        let mut feed = Feed::new(start);
        feed.pause(true, start);
        feed.fail();
        assert_eq!(feed.health(start), Health::Failed);
    }
}
