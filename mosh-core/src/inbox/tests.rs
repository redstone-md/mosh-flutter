//! The registry's filing rules, proved on a registry of each test's own: the
//! process-global one is shared with every runtime test.

use super::*;
use crate::moss_ffi::MOSS_TEST_LOCK;

fn frame(channel: &str, payload: &[u8]) -> MossReceivedMessage {
    MossReceivedMessage {
        channel: channel.to_string(),
        payload: payload.to_vec(),
    }
}

// The process-wide wrappers, which no runtime test reaches with a real moss
// callback. `drain_all` elsewhere empties every slot, so this takes the lock
// the runtime tests hold.
#[test]
fn the_process_registry_files_each_frame_under_the_owner_registered_for_it() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let media = register_bounded(|channel| channel == "test-bounded-media", 2, 3);
    let owned = register(|channel| channel == "test-owned");
    for payload in [b"a".as_slice(), b"b", b"oversize", b"c"] {
        deliver(frame("test-bounded-media", payload));
    }
    deliver(frame("test-owned", b"mine"));

    assert_eq!(
        (media.drain(), owned.drain()),
        (
            vec![
                frame("test-bounded-media", b"b"),
                frame("test-bounded-media", b"c")
            ],
            vec![frame("test-owned", b"mine")]
        )
    );
}

fn owner(slots: &mut Slots, prefix: &'static str) -> usize {
    slots.register(Box::new(move |channel| channel.starts_with(prefix)), None)
}

fn bounded(slots: &mut Slots, capacity: usize, max_payload: usize) -> usize {
    slots.register(
        Box::new(|channel| channel == "media"),
        Some((capacity, max_payload)),
    )
}

// The whole point: a drain takes its own frames and leaves everyone else's
// where they are. Under the old shared queue this was a take-all, filter,
// put-back, which is what let two drains reorder each other's leftovers.
mod drain {
    use super::*;

    #[test]
    fn frames_of_two_owners_interleaved() {
        let mut slots = Slots::new();
        let ping = owner(&mut slots, "ping/");
        let pong = owner(&mut slots, "pong/");
        slots.deliver(frame("ping/1", b"a"));
        slots.deliver(frame("pong/1", b"b"));
        slots.deliver(frame("ping/2", b"c"));

        assert_eq!(slots.drain(pong), [frame("pong/1", b"b")]);
        assert_eq!(
            slots.drain(ping),
            [frame("ping/1", b"a"), frame("ping/2", b"c")]
        );
    }

    #[test]
    fn a_queue_drained_before() {
        let mut slots = Slots::new();
        let ping = owner(&mut slots, "ping/");
        slots.deliver(frame("ping/1", b"a"));
        slots.drain(ping);

        assert_eq!(slots.drain(ping), []);
    }

    #[test]
    fn a_frame_that_arrives_after_a_drain() {
        let mut slots = Slots::new();
        let ping = owner(&mut slots, "ping/");
        slots.deliver(frame("ping/1", b"a"));
        slots.drain(ping);
        slots.deliver(frame("ping/2", b"b"));

        assert_eq!(slots.drain(ping), [frame("ping/2", b"b")]);
    }
}

mod deliver {
    use super::*;

    #[test]
    fn a_channel_two_owners_claim() {
        let mut slots = Slots::new();
        let first = owner(&mut slots, "shared/");
        let second = owner(&mut slots, "shared/");
        slots.deliver(frame("shared/1", b"a"));

        assert_eq!(
            (slots.drain(first), slots.drain(second)),
            (vec![frame("shared/1", b"a")], vec![])
        );
    }

    #[test]
    fn a_bounded_queue_past_its_capacity() {
        let mut slots = Slots::new();
        let media = bounded(&mut slots, 2, 3);
        for payload in [b"a", b"b", b"c"] {
            slots.deliver(frame("media", payload));
        }

        assert_eq!(
            slots.drain(media),
            [frame("media", b"b"), frame("media", b"c")]
        );
    }

    #[test]
    fn a_payload_exactly_at_the_bound() {
        let mut slots = Slots::new();
        let media = bounded(&mut slots, 2, 3);
        slots.deliver(frame("media", b"abc"));

        assert_eq!(slots.drain(media), [frame("media", b"abc")]);
    }

    #[test]
    fn a_payload_one_byte_over_the_bound() {
        let mut slots = Slots::new();
        let media = bounded(&mut slots, 2, 3);
        slots.deliver(frame("media", b"a"));
        slots.deliver(frame("media", b"abcd"));

        assert_eq!(slots.drain(media), [frame("media", b"a")]);
    }

    #[test]
    fn an_unbounded_queue_past_the_unclaimed_cap() {
        let mut slots = Slots::new();
        let ping = owner(&mut slots, "ping/");
        for _ in 0..=UNCLAIMED_CAP {
            slots.deliver(frame("ping/1", b"a"));
        }

        assert_eq!(slots.drain(ping).len(), UNCLAIMED_CAP + 1);
    }
}

// Frames nobody claims are bounded, and only `drain_all` reads them.
mod drain_all {
    use super::*;

    #[test]
    fn claimed_and_unclaimed_frames() {
        let mut slots = Slots::new();
        let ping = owner(&mut slots, "ping/");
        slots.deliver(frame("ping/1", b"a"));
        slots.deliver(frame("nobody/1", b"b"));

        assert_eq!(
            (slots.drain_all(), slots.drain(ping)),
            (vec![frame("nobody/1", b"b"), frame("ping/1", b"a")], vec![])
        );
    }

    #[test]
    fn unclaimed_frames_exactly_at_the_cap() {
        let mut slots = Slots::new();
        for index in 0..UNCLAIMED_CAP {
            slots.deliver(frame(&format!("nobody/{index}"), b""));
        }
        let all = slots.drain_all();

        assert_eq!(
            (all.len(), &all[0]),
            (UNCLAIMED_CAP, &frame("nobody/0", b""))
        );
    }

    #[test]
    fn one_unclaimed_frame_past_the_cap() {
        let mut slots = Slots::new();
        for index in 0..=UNCLAIMED_CAP {
            slots.deliver(frame(&format!("nobody/{index}"), b""));
        }
        let all = slots.drain_all();

        assert_eq!(
            (all.len(), &all[0]),
            (UNCLAIMED_CAP, &frame("nobody/1", b""))
        );
    }
}
