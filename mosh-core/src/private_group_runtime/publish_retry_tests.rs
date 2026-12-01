use super::*;

fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

/// A retry last attempted at `at` with peers at revision 4, next due in 6 s.
fn waiting(at: Instant) -> PublishRetry {
    PublishRetry {
        next: Some(at + seconds(6)),
        attempts: 2,
        last_attempt: Some(at),
        peer_revision: 4,
    }
}

mod due_at {
    use super::*;

    #[test]
    fn a_frame_never_attempted() {
        assert!(PublishRetry::default().due_at(Instant::now(), 0));
    }

    #[test]
    fn a_millisecond_before_the_wait_is_over() {
        let at = Instant::now();
        let now = at + seconds(6) - Duration::from_millis(1);
        assert!(!waiting(at).due_at(now, 4));
    }

    #[test]
    fn the_moment_the_wait_is_over() {
        let at = Instant::now();
        assert!(waiting(at).due_at(at + seconds(6), 4));
    }

    #[test]
    fn new_peers_three_seconds_after_the_attempt() {
        let at = Instant::now();
        assert!(waiting(at).due_at(at + seconds(3), 5));
    }

    #[test]
    fn new_peers_a_millisecond_short_of_three_seconds() {
        let at = Instant::now();
        let now = at + seconds(3) - Duration::from_millis(1);
        assert!(!waiting(at).due_at(now, 5));
    }
}

mod attempted_at {
    use super::*;

    fn after(attempts: u8, reached: bool, at: Instant) -> PublishRetry {
        let mut retry = PublishRetry {
            attempts,
            ..waiting(at)
        };
        retry.attempted_at(reached, at, 9);
        retry
    }

    #[test]
    fn the_first_frame_someone_received() {
        let at = Instant::now();
        assert_eq!(
            after(0, true, at),
            PublishRetry {
                next: Some(at + seconds(3)),
                attempts: 1,
                last_attempt: Some(at),
                peer_revision: 9,
            }
        );
    }

    #[test]
    fn the_fifth_frame_someone_received() {
        let at = Instant::now();
        assert_eq!(
            after(4, true, at),
            PublishRetry {
                next: Some(at + seconds(48)),
                attempts: 5,
                last_attempt: Some(at),
                peer_revision: 9,
            }
        );
    }

    #[test]
    fn the_sixth_frame_someone_received() {
        let at = Instant::now();
        assert_eq!(
            after(5, true, at),
            PublishRetry {
                next: Some(at + seconds(60)),
                attempts: 6,
                last_attempt: Some(at),
                peer_revision: 9,
            }
        );
    }

    #[test]
    fn a_frame_after_the_count_is_full() {
        let at = Instant::now();
        assert_eq!(
            after(u8::MAX, true, at),
            PublishRetry {
                next: Some(at + seconds(60)),
                attempts: u8::MAX,
                last_attempt: Some(at),
                peer_revision: 9,
            }
        );
    }

    #[test]
    fn a_frame_nobody_was_there_to_receive() {
        let at = Instant::now();
        assert_eq!(
            after(4, false, at),
            PublishRetry {
                next: Some(at + seconds(3)),
                attempts: 0,
                last_attempt: Some(at),
                peer_revision: 9,
            }
        );
    }
}
