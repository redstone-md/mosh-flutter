//! Whether Mosh's own delivery brings messages in right now. Android shows
//! it on the waiting notification and drops wake pushes while it holds, so
//! it must not claim more than is true.
use super::{BackgroundMode as Mode, BackgroundReachability as Reach};
use crate::moss_ffi::{ActivityMode, ActivitySnapshot};
use crate::private_dm_runtime::TorPhase;

/// Moss delivers while its waiting attachment is ready, or on screen while
/// it has a peer. Anonymous chats arrive over Tor alone, so a Tor that was
/// asked for and is not up yet keeps the answer at attaching.
pub(super) fn reachability(
    snapshot: Option<&ActivitySnapshot>,
    actual: Mode,
    tor: TorPhase,
) -> Reach {
    let Some(snapshot) = snapshot else {
        return Reach::Unavailable;
    };
    let moss = match (actual, snapshot.waiting_reachability.as_deref()) {
        (Mode::Waiting, Some("ready"))
            if snapshot.requested_activity_mode == ActivityMode::Waiting =>
        {
            Reach::Ready
        }
        (Mode::Active, _) if snapshot.peer_count > 0 => Reach::Ready,
        (_, Some("attaching")) => Reach::Attaching,
        _ => Reach::Unavailable,
    };
    match (moss, tor) {
        (Reach::Ready, TorPhase::Starting | TorPhase::Failed) => Reach::Attaching,
        (moss, _) => moss,
    }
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
            reachability(Some(&snapshot), Mode::Active, TorPhase::Idle)
        };
        assert_eq!(open(1), Reach::Ready);
        assert_eq!(open(0), Reach::Unavailable);
    }

    #[test]
    fn waiting_delivers_once_its_attachment_is_ready() {
        let waiting = |state| {
            let snapshot = moss(ActivityMode::Waiting, Some(state), 0);
            reachability(Some(&snapshot), Mode::Waiting, TorPhase::Idle)
        };
        assert_eq!(waiting("ready"), Reach::Ready);
        assert_eq!(waiting("attaching"), Reach::Attaching);
        assert_eq!(waiting("unavailable"), Reach::Unavailable);

        let mut leaving = moss(ActivityMode::Waiting, Some("ready"), 0);
        leaving.requested_activity_mode = ActivityMode::Active;
        assert_eq!(
            reachability(Some(&leaving), Mode::Waiting, TorPhase::Idle),
            Reach::Unavailable,
            "an attachment being given up is not relied on"
        );
        assert_eq!(
            reachability(None, Mode::Offline, TorPhase::Idle),
            Reach::Unavailable
        );
    }

    // A wake push is dropped while Mosh delivers by itself, and an
    // anonymous chat's message has no way in but Tor.
    #[test]
    fn a_tor_that_is_wanted_and_not_up_keeps_delivery_from_reading_ready() {
        let snapshot = moss(ActivityMode::Waiting, Some("ready"), 0);
        let with = |tor| reachability(Some(&snapshot), Mode::Waiting, tor);
        assert_eq!(with(TorPhase::Running), Reach::Ready);
        assert_eq!(with(TorPhase::Idle), Reach::Ready, "nothing needs Tor");
        assert_eq!(with(TorPhase::Starting), Reach::Attaching);
        assert_eq!(with(TorPhase::Failed), Reach::Attaching);
    }
}
