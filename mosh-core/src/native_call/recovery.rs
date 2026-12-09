use std::time::{Duration, Instant};

/// How long a call stays up without a connected path. It covers ICE's own
/// failure timeout (about 15 seconds without packets) and the restart that
/// follows once the path returns.
pub(crate) const WINDOW: Duration = Duration::from_secs(30);

/// How long an anonymous call may wait for its path through Moss relays,
/// or for its user to answer whether to go direct, before the recovery
/// window starts: opening a rendezvous and a route can take two attempts.
pub(crate) const PATH_WINDOW: Duration = Duration::from_secs(120);

/// Whether the call is held without a connection because its path is still
/// being built (`waiting`), within [`PATH_WINDOW`] of when that began.
pub(crate) fn held(since: &mut Option<Instant>, waiting: bool, now: Instant) -> bool {
    if !waiting {
        *since = None;
        return false;
    }
    now.saturating_duration_since(*since.get_or_insert(now)) < PATH_WINDOW
}

/// Whether the current connection loss has outlasted [`WINDOW`]; each loss
/// starts a new one.
pub(crate) fn expired(lost: &mut Option<Instant>, connected: bool, now: Instant) -> bool {
    if connected {
        *lost = None;
    } else {
        lost.get_or_insert(now);
    }
    lost.is_some_and(|at| now.saturating_duration_since(at) >= WINDOW)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_connection_loss_gets_a_new_thirty_second_recovery_window() {
        let started = Instant::now();
        let now = started + Duration::from_secs(60);
        let mut lost = None;
        assert!(!expired(&mut lost, true, now));
        assert!(!expired(&mut lost, false, now));
        assert!(!expired(&mut lost, false, now + Duration::from_secs(29)));
        assert!(expired(&mut lost, false, now + Duration::from_secs(30)));
        assert!(!expired(&mut lost, true, now + Duration::from_secs(31)));
        assert!(!expired(&mut lost, false, now + Duration::from_secs(40)));
    }

    #[test]
    fn a_call_waiting_for_its_anonymous_path_is_held_for_two_minutes() {
        let now = Instant::now();
        let mut since = None;
        assert!(held(&mut since, true, now));
        assert!(held(&mut since, true, now + Duration::from_secs(119)));
        assert!(!held(&mut since, true, now + Duration::from_secs(120)));
        assert!(!held(&mut since, false, now + Duration::from_secs(121)));
        assert!(held(&mut since, true, now + Duration::from_secs(122)));
    }
}
