//! Whether Mosh's own delivery brings messages in right now. Android shows
//! Moss's side on the waiting notification and drops wake pushes while both
//! Moss and a wanted Tor deliver, so neither may claim more than is true.
use super::{BackgroundMode as Mode, BackgroundReachability as Reach};
use crate::moss_ffi::{ActivityMode, ActivitySnapshot};
use crate::private_dm_runtime::TorPhase;

/// Moss delivers while its waiting attachment is ready, or on screen while
/// it has a peer. Android's waiting notification shows this alone.
pub(super) fn reachability(snapshot: Option<&ActivitySnapshot>, actual: Mode) -> Reach {
    let Some(snapshot) = snapshot else {
        return Reach::Unavailable;
    };
    match (actual, snapshot.waiting_reachability.as_deref()) {
        (Mode::Waiting, Some("ready"))
            if snapshot.requested_activity_mode == ActivityMode::Waiting =>
        {
            Reach::Ready
        }
        (Mode::Active, _) if snapshot.peer_count > 0 => Reach::Ready,
        (_, Some("attaching")) => Reach::Attaching,
        _ => Reach::Unavailable,
    }
}

/// Whether a Tor that was asked for is not up: rooms reached only over it
/// get nothing then, so their wake pushes must be shown. Dart reads the
/// phase itself (`tor_status`); here a change of it asks for a new turn.
pub(super) fn tor_down(tor: TorPhase) -> bool {
    matches!(tor, TorPhase::Starting | TorPhase::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moss(mode: ActivityMode, waiting: Option<&str>, peers: i32) -> ActivitySnapshot {
        ActivitySnapshot {
            activity_mode: mode,
            requested_activity_mode: mode,
            waiting_reachability: waiting.map(str::to_string),
            waiting_attachment_count: 0,
            peer_count: peers,
        }
    }

    // Regression: only waiting ever read as ready, so an open Mosh said
    // "Connecting…" on its notification, showed wake pushes for messages
    // already on screen and never cleared the ones shown before.
    #[test]
    fn an_open_mosh_with_a_peer_delivers_and_one_without_does_not() {
        let open = |peers| {
            let snapshot = moss(ActivityMode::Active, None, peers);
            reachability(Some(&snapshot), Mode::Active)
        };
        assert_eq!(open(1), Reach::Ready);
        assert_eq!(open(0), Reach::Unavailable);
    }

    #[test]
    fn waiting_delivers_once_its_attachment_is_ready() {
        let waiting = |state| {
            let snapshot = moss(ActivityMode::Waiting, Some(state), 0);
            reachability(Some(&snapshot), Mode::Waiting)
        };
        assert_eq!(waiting("ready"), Reach::Ready);
        assert_eq!(waiting("attaching"), Reach::Attaching);
        assert_eq!(waiting("unavailable"), Reach::Unavailable);

        let mut leaving = moss(ActivityMode::Waiting, Some("ready"), 0);
        leaving.requested_activity_mode = ActivityMode::Active;
        assert_eq!(
            reachability(Some(&leaving), Mode::Waiting),
            Reach::Unavailable,
            "an attachment being given up is not relied on"
        );
        assert_eq!(reachability(None, Mode::Offline), Reach::Unavailable);
    }

    // A wake push is dropped while Mosh delivers by itself, and an
    // anonymous chat's message has no way in but Tor. The waiting
    // notification does not follow it: Moss still delivers.
    #[test]
    fn only_a_tor_that_is_wanted_and_not_up_counts_as_down() {
        assert!(!tor_down(TorPhase::Running));
        assert!(!tor_down(TorPhase::Idle), "nothing needs Tor");
        assert!(tor_down(TorPhase::Starting));
        assert!(tor_down(TorPhase::Failed));
    }
}
