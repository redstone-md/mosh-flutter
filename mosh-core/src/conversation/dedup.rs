//! Remembers which frames already arrived, so a repeat is not applied twice.
//!
//! Moss can deliver the same frame more than once, and peers re-send on
//! purpose when they think something was lost. A frame is identified by the
//! channel it came on plus the hash of its bytes. The buffer holds the last
//! few thousand of those keys and forgets the oldest, which is enough: a
//! repeat that arrives thousands of frames later is not a repeat any more.
//!
//! Which frames to run past this is the kind's decision, not the buffer's. A
//! DM, for instance, keeps its handshake and its chunk traffic out of it,
//! because there a re-send is the recovery mechanism.

use std::collections::{HashSet, VecDeque};

use crate::attachment_crypto::sha256_hex;

/// How many frame keys to keep. Roughly a session's worth of recent traffic.
const SEEN_FRAME_CAP: usize = 4096;

#[derive(Default)]
pub struct SeenFrames {
    keys: HashSet<String>,
    order: VecDeque<String>,
}

impl SeenFrames {
    pub(crate) fn contains(&self, channel: &str, payload: &[u8]) -> bool {
        self.keys.contains(&Self::key(channel, payload))
    }

    /// Records a frame and says whether it had already been recorded.
    pub fn seen_before(&mut self, channel: &str, payload: &[u8]) -> bool {
        self.remember(Self::key(channel, payload))
    }

    /// Records one key, forgetting the oldest past the cap, and says whether
    /// it was already held.
    fn remember(&mut self, key: String) -> bool {
        if !self.keys.insert(key.clone()) {
            return true;
        }
        self.order.push_back(key);
        if self.order.len() > SEEN_FRAME_CAP {
            if let Some(evicted) = self.order.pop_front() {
                self.keys.remove(&evicted);
            }
        }
        false
    }

    fn key(channel: &str, payload: &[u8]) -> String {
        format!("{channel}:{}", sha256_hex(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_frame_twice_is_spotted() {
        let mut seen = SeenFrames::default();

        assert!(!seen.seen_before("chat", b"hello"));
        assert!(seen.seen_before("chat", b"hello"));
    }

    #[test]
    fn the_channel_is_part_of_the_key() {
        let mut seen = SeenFrames::default();

        assert!(!seen.seen_before("chat", b"hello"));
        assert!(!seen.seen_before("blob", b"hello"));
    }

    /// A buffer that holds `first`, then `fillers` keys after it. Plain keys:
    /// hashing thousands of payloads is what made this slow.
    fn filled(fillers: usize) -> SeenFrames {
        let mut seen = SeenFrames::default();
        seen.remember("first".into());
        for index in 0..fillers {
            seen.remember(format!("filler-{index}"));
        }
        seen
    }

    mod remember {
        use super::*;

        #[test]
        fn the_oldest_key_with_the_buffer_exactly_full() {
            assert!(filled(SEEN_FRAME_CAP - 1).remember("first".into()));
        }

        // Pushed out by the filler, so it reads as new again.
        #[test]
        fn the_oldest_key_one_past_a_full_buffer() {
            assert!(!filled(SEEN_FRAME_CAP).remember("first".into()));
        }

        #[test]
        fn the_newest_key_one_past_a_full_buffer() {
            let newest = format!("filler-{}", SEEN_FRAME_CAP - 1);
            assert!(filled(SEEN_FRAME_CAP).remember(newest));
        }
    }
}
