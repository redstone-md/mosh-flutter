use super::*;
use crate::private_dm_runtime::transport::memory::MemoryNet;

#[test]
fn maximum_packet_can_refill_depleted_budgets_before_expiring() {
    for carrier in [Carrier::Direct, Carrier::Relayed, Carrier::Onion] {
        for priority in [false, true] {
            let started = Instant::now();
            let limits = capacity(carrier);
            let mut queue = Queue {
                carrier,
                ..Default::default()
            };
            let size = super::super::library::MAX_PACKET + 20;
            let bytes = carrier.cost(size);
            queue.lane(priority).push_back(Packet {
                peer: "remote".into(),
                priority,
                bytes: vec![1; size],
                queued: started,
            });
            let mut total = Budget::new(limits.total_bytes_per_second, started);
            let mut video = Budget::new(limits.video_bytes_per_second, started);
            assert!(matches!(
                queue.next(&mut total, &mut video, started),
                Next::Wait(_)
            ));
            let rate = if priority {
                limits.total_bytes_per_second
            } else {
                limits.video_bytes_per_second
            };
            let refilled = started
                + Duration::from_secs_f64(bytes as f64 / rate as f64)
                + Duration::from_millis(1);
            assert!(matches!(
                queue.next(&mut total, &mut video, refilled),
                Next::Send(_)
            ));
            assert_eq!(queue.lanes.dropped(), 0);
        }
    }
}

#[test]
fn a_late_sender_wakeup_preserves_a_refilled_video_packet() {
    let started = Instant::now();
    let mut queue = Queue {
        carrier: Carrier::Relayed,
        ..Default::default()
    };
    queue.video.push_back(Packet {
        peer: "remote".into(),
        priority: false,
        bytes: vec![1; super::super::library::MAX_PACKET + 20],
        queued: started,
    });
    let limits = capacity(Carrier::Relayed);
    let mut total = Budget::new(limits.total_bytes_per_second, started);
    let mut video = Budget::new(limits.video_bytes_per_second, started);
    assert!(matches!(
        queue.next(&mut total, &mut video, started + Duration::from_millis(150)),
        Next::Send(_)
    ));
    assert_eq!(queue.lanes.dropped(), 0);
}

#[test]
fn video_bursts_fit_the_direct_and_relay_queue_deadlines() {
    for (relayed, credit_ms) in [(true, 0), (true, 120), (false, 0), (false, 120)] {
        let carrier = if relayed {
            Carrier::Relayed
        } else {
            Carrier::Direct
        };
        let started = Instant::now();
        let mut now = started + Duration::from_millis(credit_ms);
        let limits = capacity(carrier);
        let mut total = Budget::new(limits.total_bytes_per_second, started);
        let mut video = Budget::new(limits.video_bytes_per_second, started);
        let mut queue = Queue {
            carrier,
            ..Default::default()
        };
        let packet_count = if relayed { 8 } else { 4 };
        for sequence in 0..packet_count {
            queue.video.push_back(Packet {
                peer: "remote".into(),
                priority: false,
                bytes: vec![sequence as u8; 1473],
                queued: now,
            });
        }
        let mut packets = Vec::new();
        while !queue.video.is_empty() {
            match queue.next(&mut total, &mut video, now) {
                Next::Send(packet) => packets.push(packet),
                Next::Wait(wait) => now += wait + Duration::from_micros(1),
            }
        }
        assert_eq!(
            packets.len(),
            packet_count,
            "one missing fragment loses the video frame"
        );
        assert_eq!(queue.lanes.dropped(), 0);
        for (sequence, packet) in packets.iter().enumerate() {
            assert_eq!(packet.bytes, vec![sequence as u8; 1473]);
        }
    }
}

#[test]
fn waiting_video_preserves_capacity_for_audio_and_control() {
    let started = Instant::now();
    let mut queue = Queue {
        carrier: Carrier::Relayed,
        ..Default::default()
    };
    let mut total = Budget::new(48_000, started);
    let mut video = Budget::new(32_000, started);
    queue.video.push_back(Packet {
        peer: "remote".into(),
        priority: false,
        bytes: vec![1; 1400],
        queued: started,
    });
    assert!(matches!(
        queue.next(&mut total, &mut video, started),
        Next::Wait(_)
    ));
    queue.priority.push_back(Packet {
        peer: "remote".into(),
        priority: true,
        bytes: vec![2; 16],
        queued: started,
    });
    let Next::Send(audio) = queue.next(&mut total, &mut video, started + Duration::from_millis(1))
    else {
        panic!("available audio capacity cannot be spent by waiting video");
    };
    assert_eq!(audio.bytes, vec![2; 16]);
    assert_eq!(video.available, 0.0);
    let Next::Send(frame) = queue.next(&mut total, &mut video, started + Duration::from_millis(44))
    else {
        panic!("video must remain queued until both budgets are available");
    };
    assert_eq!(frame.bytes, vec![1; 1400]);
    assert_eq!(queue.lanes.dropped(), 0);
}

#[test]
fn packets_older_than_the_queue_deadline_are_never_sent() {
    let now = Instant::now();
    let mut queue = Queue::default();
    queue.video.push_back(Packet {
        peer: "remote".into(),
        priority: false,
        bytes: vec![0; 100],
        queued: now - Duration::from_millis(501),
    });
    let next = queue.next(
        &mut Budget::new(48_000, now),
        &mut Budget::new(32_000, now),
        now,
    );
    assert!(matches!(next, Next::Wait(Duration::ZERO)));
    assert!(queue.video.is_empty());
    assert_eq!(queue.lanes.video.aged, 1);
    assert_eq!(queue.lanes.dropped(), 1);
}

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
fn transport_refusal_is_reported_without_requeueing() {
    let net = MemoryNet::new();
    let sender = Sender::new(net.endpoint("local"));
    sender
        .link(&"missing".into(), &[9; 16])
        .send(&[2; 16], true);
    let deadline = Instant::now() + Duration::from_secs(1);
    while sender.dropped() == 0 {
        assert!(
            Instant::now() < deadline,
            "transport refusal was not observed"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(sender.dropped(), 1);
    assert_eq!(sender.lanes().audio.refused, 1);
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

#[cfg(feature = "native-media-tests")]
#[path = "packet_trace.rs"]
mod trace;

#[cfg(feature = "native-media-tests")]
#[path = "packet_stall_tests.rs"]
mod stall;

#[cfg(feature = "native-media-tests")]
#[path = "presentation_tests.rs"]
mod presentation;

#[cfg(feature = "native-media-tests")]
mod native {
    use super::*;
    use crate::native_call::{
        types::Binding,
        {courier::Wire, library::Engine},
    };
    use crate::private_dm_runtime::transport::PeerTransport;
    use serde_json::json;

    // Measure after codec adaptation; freshness is checked throughout.
    const WARMUP: Duration = Duration::from_secs(8);

    #[test]
    #[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
    fn relay_video_does_not_lose_fresh_decoded_frames() {
        let net = MemoryNet::new();
        let a = net.endpoint("a");
        let b = net.endpoint("b");
        net.link_both("a", "b", PeerTransport::Relayed);
        let sending = Sender::new(a.clone());
        let returning = Sender::new(b.clone());
        sending.carrier(Carrier::Relayed);
        returning.carrier(Carrier::Relayed);
        let mut planes = vec![0; 640 * 360 * 3 / 2];
        pattern(&mut planes, 0);
        let mut decoded_pixels = vec![0; 640 * 360 * 4];
        let (mut caller, mut callee) = pair(
            true,
            sending.link(&"b".into(), &[9; 16]),
            returning.link(&"a".into(), &[9; 16]),
        );
        let started = Instant::now();
        let mut trace = trace::Trace::new(started);
        let interval = Duration::from_millis(66);
        let mut capture_at = started + interval;
        let mut decoded = started;
        let mut sequence = 0;
        let mut initial_sequence = None;
        let mut tick = 0;
        while started.elapsed() < WARMUP + Duration::from_secs(8) {
            let now = Instant::now();
            if now >= capture_at {
                while capture_at <= now {
                    capture_at += interval;
                }
                motion(&mut planes, tick);
                assert!(caller.push(640, 360, &planes));
                tick += 1;
            }
            forward(&mut caller, &mut callee);
            forward(&mut callee, &mut caller);
            let frame = callee.frame(sequence, &mut decoded_pixels);
            assert!(
                sequence > 0 || started.elapsed() < Duration::from_secs(3),
                "relay did not decode startup video"
            );
            if let Some(frame) = frame {
                sequence = frame.sequence;
                decoded = Instant::now();
            }
            if started.elapsed() >= WARMUP {
                initial_sequence.get_or_insert(sequence);
            }
            trace.observe(&sending, tick, sequence);
            assert_fresh(
                sequence,
                decoded,
                &sending,
                &mut caller,
                &mut callee,
                &trace,
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let sustained = sequence - initial_sequence.unwrap();
        assert_sustained(sustained, tick, &sending, &mut caller, &mut callee, &trace);
    }

    fn assert_sustained(
        decoded: u64,
        captured: usize,
        sender: &Sender,
        caller: &mut Engine,
        callee: &mut Engine,
        trace: &trace::Trace,
    ) {
        assert!(
            decoded >= 30,
            "remote video stalled: {decoded} decoded after warmup, {captured} total captured; {} packets lost; sender: {}; receiver: {}; trace: {}",
            sender.dropped(),
            caller.ask(json!({"action":"snapshot"})).unwrap(),
            callee.ask(json!({"action":"snapshot"})).unwrap(),
            trace.snapshot()
        );
    }

    fn assert_fresh(
        sequence: u64,
        decoded: Instant,
        sender: &Sender,
        caller: &mut Engine,
        callee: &mut Engine,
        trace: &trace::Trace,
    ) {
        assert!(
            sequence == 0 || decoded.elapsed() < Duration::from_secs(1),
            "remote video expired at frame {sequence}; lost packets: {}; sender: {}; receiver: {}; trace: {}",
            sender.dropped(),
            caller.ask(json!({"action":"snapshot"})).unwrap(),
            callee.ask(json!({"action":"snapshot"})).unwrap(),
            trace.snapshot()
        );
    }

    pub(super) fn pair(
        relayed: bool,
        caller_wire: Box<dyn Wire>,
        callee_wire: Box<dyn Wire>,
    ) -> (Engine, Engine) {
        let binding = Binding {
            session_id: "dm".into(),
            call_id: "call".into(),
            caller: "a".into(),
            callee: "b".into(),
            media_session: vec![9; 16],
        };
        let mut caller = Engine::new(&binding, true, caller_wire).unwrap();
        let mut callee = Engine::new(&binding, false, callee_wire).unwrap();
        let offer = caller.ask(json!({"action":"offer"})).unwrap();
        let answer = callee
            .ask(json!({"action":"remote", "description":offer}))
            .unwrap();
        caller
            .ask(json!({"action":"remote", "description":answer}))
            .unwrap();
        caller
            .ask(json!({"action":"choices", "microphone":false, "video":true}))
            .unwrap();
        for engine in [&mut caller, &mut callee] {
            engine.ask(json!({"action":"start"})).unwrap();
            engine
                .ask(
                    json!({"action":"budget", "max_bps":capacity(if relayed { Carrier::Relayed } else { Carrier::Direct }).encoder_bits_per_second}),
                )
                .unwrap();
        }
        (caller, callee)
    }

    /// The signals the owner step carries; packets travel over each
    /// engine's wire.
    pub(super) fn forward(from: &mut Engine, to: &mut Engine) {
        let gathered = from.ask(json!({"action":"tick"})).unwrap();
        to.ask(json!({"action":"tick", "candidates":gathered["candidates"]}))
            .unwrap();
    }

    /// A 640x360 I420 frame of detail with a flat block in its middle. The
    /// luma carries half the range and the chroma a sixteenth, about what a
    /// picture of per-pixel random colours has once it is I420.
    pub(super) fn pattern(planes: &mut [u8], tick: usize) {
        let (luma, chroma) = planes.split_at_mut(640 * 360);
        let detail = |index: usize| (index as u32).wrapping_mul(2_654_435_761);
        for (index, sample) in luma.iter_mut().enumerate() {
            *sample = 64 + (detail(index) >> 25) as u8;
        }
        for (index, sample) in chroma.iter_mut().enumerate() {
            *sample = 120 + (detail(index) >> 28) as u8;
        }
        motion(planes, tick);
    }

    /// Repaints the block, as something moving before the camera would.
    pub(super) fn motion(planes: &mut [u8], tick: usize) {
        for row in planes[..640 * 360]
            .chunks_exact_mut(640)
            .skip(120)
            .take(120)
        {
            row[240..400].fill((tick * 7) as u8);
        }
    }
}
