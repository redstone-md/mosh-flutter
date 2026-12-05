//! One bounded owner for recipient-directed history, separate from call packets.
pub(crate) const PREFIX: &[u8] = b"mosh-history-v1\0";

pub(crate) struct Packet {
    /// Callback-provided claim; only the kind's signature/membership checks
    /// authenticate it. Tor names no sending node, so its frames claim none.
    pub claimed_peer: Option<String>,
    pub payload: Vec<u8>,
}

mod bounded;
mod generation;
mod worker;
use bounded::Bounded;
pub(crate) use generation::{active_sends, DispatchGeneration, DispatchPermit};
use std::sync::Mutex;
pub(crate) use worker::enqueue;

static INBOUND: Mutex<Bounded<Packet>> = Mutex::new(Bounded::new());

/// Hands a directed carrier to `send` at once, under the permit the queued
/// Moss send would wait for. For a carrier that only queues the frame
/// (Tor), so no worker has to keep the runtime from blocking.
pub(crate) fn hand_over(
    permit: DispatchPermit,
    send: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    match permit.claim() {
        Some(_active) => send(),
        None => Ok(()),
    }
}

/// True means this prefix is owned here, including frames dropped by its limits.
pub(crate) fn offer(from_peer: &str, payload: &[u8]) -> bool {
    offer_into(&INBOUND, from_peer, payload)
}

/// `offer` against the given queue; the process has one, `INBOUND`.
fn offer_into(inbound: &Mutex<Bounded<Packet>>, from_peer: &str, payload: &[u8]) -> bool {
    let Some(body) = payload.strip_prefix(PREFIX) else {
        return false;
    };
    if payload.len() <= crate::conversation::MAX_PUBLISH_BYTES && from_peer.len() <= 128 {
        push(
            inbound,
            Some(from_peer),
            body,
            payload.len() + from_peer.len(),
        );
    }
    true
}

/// A directed frame Tor carried, for the same reader as `offer`. Tor names
/// no sending node, so only the frame's signed keys bind it (ADR 0059).
pub(crate) fn offer_from_tor(payload: &[u8]) {
    if payload.len() <= crate::conversation::MAX_PUBLISH_BYTES
        && crate::api::background::history_execution_allowed()
    {
        push(&INBOUND, None, payload, payload.len());
    }
}

fn push(inbound: &Mutex<Bounded<Packet>>, from_peer: Option<&str>, body: &[u8], bytes: usize) {
    let mut queue = inbound.lock().unwrap_or_else(|p| p.into_inner());
    if queue.has_room(bytes) {
        queue.push(
            Packet {
                claimed_peer: from_peer.map(Into::into),
                payload: body.into(),
            },
            bytes,
        );
    }
}

/// The group history owner is the only reader; callback claims remain untrusted.
pub(crate) fn drain() -> Vec<Packet> {
    INBOUND.lock().unwrap_or_else(|p| p.into_inner()).drain()
}

/// Explicit execution shutdown/reset only; timed UI locks keep background work alive.
pub(crate) fn cancel_pending() {
    generation::cancel();
    worker::cancel_queued();
    INBOUND.lock().unwrap_or_else(|p| p.into_inner()).drain();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::MAX_PUBLISH_BYTES;

    /// Offers each payload from `peer` to a queue of the test's own and says
    /// what each offer answered and what the queue then holds.
    /// What a queue holds: each frame's claimed node and its body.
    type Held = Vec<(Option<String>, Vec<u8>)>;

    fn offered(peer: &str, payloads: &[Vec<u8>]) -> (Vec<bool>, Held) {
        let inbound = Mutex::new(Bounded::new());
        let answers = payloads
            .iter()
            .map(|payload| offer_into(&inbound, peer, payload))
            .collect();
        let held = inbound
            .into_inner()
            .unwrap()
            .drain()
            .into_iter()
            .map(|packet| (packet.claimed_peer, packet.payload))
            .collect();
        (answers, held)
    }

    fn history(body: &[u8]) -> Vec<u8> {
        [PREFIX, body].concat()
    }

    // The process-wide queue behind `offer` and `drain`, which no other test
    // reaches. The group runtime's tests drain it, so this takes their lock.
    #[test]
    fn the_process_inbox_hands_an_offered_frame_to_its_reader() {
        let _lock = crate::moss_ffi::MOSS_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        drain();
        assert!(offer("peer", &history(b"signed-body")));
        let held: Vec<_> = drain()
            .into_iter()
            .map(|packet| (packet.claimed_peer, packet.payload))
            .collect();

        assert_eq!(held, vec![(Some("peer".into()), b"signed-body".to_vec())]);
    }

    mod offer_into {
        use super::*;

        #[test]
        fn an_ordinary_call_packet() {
            assert_eq!(
                offered("peer", &[b"ordinary-call-packet".to_vec()]),
                (vec![false], vec![])
            );
        }

        #[test]
        fn a_history_frame() {
            assert_eq!(
                offered("peer", &[history(b"signed-body")]),
                (
                    vec![true],
                    vec![(Some("peer".into()), b"signed-body".to_vec())]
                )
            );
        }

        #[test]
        fn a_frame_exactly_at_the_publish_limit() {
            let body = vec![0; MAX_PUBLISH_BYTES - PREFIX.len()];
            assert_eq!(
                offered("peer", &[history(&body)]),
                (vec![true], vec![(Some("peer".into()), body)])
            );
        }

        #[test]
        fn a_frame_one_byte_over_the_publish_limit() {
            let body = vec![0; MAX_PUBLISH_BYTES - PREFIX.len() + 1];
            assert_eq!(offered("peer", &[history(&body)]), (vec![true], vec![]));
        }

        #[test]
        fn a_claimed_peer_of_exactly_128_bytes() {
            let peer = "p".repeat(128);
            assert_eq!(
                offered(&peer, &[history(b"body")]),
                (vec![true], vec![(Some(peer.clone()), b"body".to_vec())])
            );
        }

        #[test]
        fn a_claimed_peer_of_129_bytes() {
            let peer = "p".repeat(129);
            assert_eq!(offered(&peer, &[history(b"body")]), (vec![true], vec![]));
        }

        #[test]
        fn one_frame_past_the_32_frame_budget() {
            let (answers, held) = offered("peer", &vec![history(b"body"); 33]);
            assert_eq!((answers, held.len()), (vec![true; 33], 32));
        }

        // 17 carriers of 60 000 bytes fit 1 MiB; the 18th does not.
        #[test]
        fn one_frame_past_the_byte_budget() {
            let (answers, held) = offered("peer", &vec![history(&[0; 60_000]); 18]);
            assert_eq!((answers, held.len()), (vec![true; 18], 17));
        }
    }
}
