//! The engine's packets keep flowing both ways while the owner step stalls.
use super::native::{forward, motion, pair, pattern};
use super::*;
use crate::native_call::{courier::Wire, library::Engine};
use crate::private_dm_runtime::transport::PeerTransport;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
// test-policy: skip MOSH-82 -- drives two real engines loaded from MOSH_MEDIA_ENGINE
#[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
fn owner_stalls_longer_than_the_packet_age_lose_no_outgoing_video() {
    // The field call lost ~1000 packets in 77 s while the owner step stalled.
    let (_net, sending, returning) = direct_senders();
    let mut planes = vec![0; 1280 * 720 * 3 / 2];
    let emitted = Arc::new(AtomicUsize::new(0));
    let counting = Box::new(Counting {
        wire: sending.link(&"b".into(), &[9; 16]),
        sent: emitted.clone(),
    });
    let (mut caller, mut callee) = pair(false, counting, returning.link(&"a".into(), &[9; 16]));
    let started = Instant::now();
    let mut tick = 0;
    while started.elapsed() < Duration::from_secs(8) {
        noise(&mut planes, tick);
        assert!(caller.push(1280, 720, &planes));
        tick += 1;
        forward(&mut caller, &mut callee);
        forward(&mut callee, &mut caller);
        let stall = tick % 25 == 0;
        // test-policy: wait MOSH-82 -- the engine ages packets by wall clock, so the owner stalls in real time
        std::thread::sleep(Duration::from_millis(if stall { 300 } else { 40 }));
    }
    let snapshot = caller.ask(json!({"action":"snapshot"})).unwrap();
    let dropped = &snapshot["queue_dropped"];
    let dropped = dropped["full"].as_u64().unwrap() + dropped["stale"].as_u64().unwrap();
    let emitted = emitted.load(Ordering::Relaxed);
    assert!(
        emitted > 500,
        "{emitted} packets carried too little video: {snapshot}"
    );
    assert!(
        dropped * 100 <= emitted as u64,
        "{dropped} of {emitted} outgoing packets dropped before Moss: {snapshot}"
    );
}

#[test]
// test-policy: skip MOSH-83 -- drives two real engines loaded from MOSH_MEDIA_ENGINE
#[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
fn owner_stalls_do_not_hold_back_inbound_video() {
    // The field call's jitter buffers grew while the owner step stalled,
    // because inbound packets waited for it. The packet thread carries them
    // now, so the callee goes on decoding while its owner does nothing.
    let (_net, sending, returning) = direct_senders();
    let (mut caller, mut callee) = pair(
        false,
        sending.link(&"b".into(), &[9; 16]),
        returning.link(&"a".into(), &[9; 16]),
    );
    let mut planes = vec![0; 640 * 360 * 3 / 2];
    pattern(&mut planes, 0);
    let mut pixels = vec![0; 640 * 360 * 4];
    let mut latest = 0;
    // Frames decoded while the callee's owner sat idle, and while it ran.
    let (mut idle, mut served) = (0, 0);
    for tick in 0..WARMUP + PERIODS * PERIOD {
        motion(&mut planes, tick);
        assert!(caller.push(640, 360, &planes));
        // After the warm-up the callee's owner does nothing every other period.
        let period = tick.checked_sub(WARMUP).map(|since| since / PERIOD);
        let stalls = period.is_some_and(|period| period.is_multiple_of(2));
        if period.is_none() {
            forward(&mut caller, &mut callee);
            forward(&mut callee, &mut caller);
        } else {
            serve(&mut caller);
            if !stalls {
                serve(&mut callee);
            }
        }
        // test-policy: wait MOSH-83 -- libwebrtc buffers by wall clock, so the owner stalls in real time
        std::thread::sleep(Duration::from_millis(40));
        // Reading the latest frame takes no owner pass.
        let before = latest;
        if let Some(frame) = callee.frame(latest, &mut pixels) {
            latest = frame.sequence;
        }
        match period {
            Some(_) if stalls => idle += latest - before,
            Some(_) => served += latest - before,
            None => {}
        }
    }
    // A callee that waits for its owner decodes almost nothing while it idles.
    assert!(
        idle + served >= (PERIODS * PERIOD / 2) as u64 && idle * 2 >= served,
        "{idle} frames were decoded while the owner sat idle and {served} while it ran"
    );
}

/// The call's start, in ticks of 40 ms.
const WARMUP: usize = 75;
/// How long the callee's owner stays idle or runs, in ticks of 40 ms.
const PERIOD: usize = 12;
/// Idle and running periods after the warm-up, half of each.
const PERIODS: usize = 8;

/// Two senders joined by a direct path, and the net that carries it.
fn direct_senders() -> (Arc<MemoryNet>, Sender, Sender) {
    let net = MemoryNet::new();
    let (a, b) = (net.endpoint("a"), net.endpoint("b"));
    net.link_both("a", "b", PeerTransport::Direct);
    let (sending, returning) = (Sender::new(a), Sender::new(b));
    sending.carrier(Carrier::Direct);
    returning.carrier(Carrier::Direct);
    (net, sending, returning)
}

/// One owner pass that touches no other engine.
fn serve(engine: &mut Engine) {
    engine.ask(json!({"action":"tick"})).unwrap();
}

/// Counts the packets its wire sends.
struct Counting {
    wire: Box<dyn Wire>,
    sent: Arc<AtomicUsize>,
}

impl Wire for Counting {
    fn send(&mut self, packet: &[u8], priority: bool) {
        self.sent.fetch_add(1, Ordering::Relaxed);
        self.wire.send(packet, priority);
    }

    fn receive(&mut self, deliver: &mut dyn FnMut(&[u8])) {
        self.wire.receive(deliver);
    }
}

/// Detail no encoder can compress away, so the call fills its budget.
fn noise(planes: &mut [u8], tick: usize) {
    let mut state = tick as u64 | 1;
    for chunk in planes.chunks_exact_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        chunk.copy_from_slice(&state.to_le_bytes());
    }
}
