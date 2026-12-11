// What the sender counts per lane and cause when it drops a packet.

use super::*;
use crate::private_dm_runtime::transport::memory::MemoryNet;

#[test]
fn a_full_lane_drops_its_oldest_packet_and_counts_it_on_that_lane() {
    let shared = Shared {
        queue: Mutex::new(Queue::default()),
        changed: Condvar::new(),
    };
    let peer = AccountId::from("remote");
    for _ in 0..=VIDEO_LANE_CAPACITY {
        shared.enqueue(&peer, &[9; 16], &[1; 100], false);
    }
    for _ in 0..=PRIORITY_LANE_CAPACITY + 1 {
        shared.enqueue(&peer, &[9; 16], &[2; 16], true);
    }
    let queue = shared.queue.lock().unwrap();
    assert_eq!(queue.lanes.video.full, 1);
    assert_eq!(queue.lanes.audio.full, 2);
    assert_eq!(queue.video.len(), VIDEO_LANE_CAPACITY);
    assert_eq!(queue.priority.len(), PRIORITY_LANE_CAPACITY);
}

#[test]
fn a_packet_larger_than_the_engine_sends_counts_as_too_large() {
    let shared = Shared {
        queue: Mutex::new(Queue::default()),
        changed: Condvar::new(),
    };
    let oversized = vec![0; super::super::library::MAX_PACKET + 1];
    shared.enqueue(&"remote".into(), &[9; 16], &oversized, false);
    let queue = shared.queue.lock().unwrap();
    assert!(queue.video.is_empty());
    assert_eq!(queue.lanes.video.too_large, 1);
}

#[test]
fn the_onion_refusing_a_large_packet_is_told_apart_from_other_refusals() {
    let mut lanes = Lanes::default();
    refused(&mut lanes, false, TOO_LARGE_FOR_ONION);
    refused(&mut lanes, true, "peer unreachable");
    assert_eq!(lanes.video.too_large, 1);
    assert_eq!(lanes.audio.refused, 1);
    assert_eq!(lanes.dropped(), 2);
}

#[test]
fn a_new_call_starts_with_empty_lanes_and_no_drops() {
    let net = MemoryNet::new();
    let sender = Sender::new(net.endpoint("local"));
    sender
        .link(&"missing".into(), &[9; 16])
        .send(&[0; super::super::library::MAX_PACKET + 1], false);
    assert_eq!(sender.lanes().video.too_large, 1);
    sender.reset();
    assert_eq!(sender.lanes(), Lanes::default());
}
