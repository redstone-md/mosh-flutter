//! A call's packets over Moss. A slow relay cannot stall capture, decoding
//! or call commands.
use super::courier::Wire;
pub(super) use super::sender_lanes::Lanes;
use super::sender_lanes::{Cause, Lane};
use crate::account_id::AccountId;
use crate::private_dm_runtime::transport::call_path::TOO_LARGE_FOR_ONION;
use crate::private_dm_runtime::transport::{call_packet_channel, DmTransport};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

struct Packet {
    peer: AccountId,
    /// The lane it waits in, kept for a refusal counted after it left.
    priority: bool,
    bytes: Vec<u8>,
    queued: Instant,
}
// Relay keyframe bursts need more than 200 ms to drain, plus scheduler headroom.
const MAX_QUEUE_AGE: Duration = Duration::from_millis(500);
/// Packets a lane holds; a new one past this pushes the oldest out.
const PRIORITY_LANE_CAPACITY: usize = 32;
const VIDEO_LANE_CAPACITY: usize = 96;

pub(super) struct Capacity {
    pub total_bytes_per_second: usize,
    pub video_bytes_per_second: usize,
    pub encoder_bits_per_second: u64,
}

/// What takes a call's packets, which sets how fast they may leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Carrier {
    Direct,
    /// Moss's own relay, or no path yet.
    #[default]
    Relayed,
    /// Moss onion relays (MOSH-179). Every packet is a fixed-size Sphinx
    /// packet on the wire, and each relay forwards both directions of a call
    /// within its owner's budget (256 KiB/s by default), so video is held to
    /// a few packets a second next to audio.
    Onion,
    /// Moss fast relays a Mosh+ device paid with tokens (MOSH-180): the same
    /// Sphinx packets, on a budget each relay keeps for this route alone
    /// (1 MiB/s by default), so video runs as on a direct call.
    FastOnion,
}

/// The size of one Sphinx packet, whatever it carries.
pub(super) const ONION_PACKET_BYTES: usize = 2114;

impl Carrier {
    /// The bytes a packet costs the carrier's budget.
    fn cost(self, bytes: usize) -> usize {
        match self {
            Carrier::Onion | Carrier::FastOnion => ONION_PACKET_BYTES,
            Carrier::Direct | Carrier::Relayed => bytes,
        }
    }
}

/// Keep engine rates below the carrier's envelope, including packet framing.
pub(super) fn capacity(carrier: Carrier) -> Capacity {
    match carrier {
        Carrier::Relayed => Capacity {
            total_bytes_per_second: 48_000,
            video_bytes_per_second: 32_000,
            encoder_bits_per_second: 224_000,
        },
        Carrier::Direct => Capacity {
            total_bytes_per_second: 500_000,
            video_bytes_per_second: 450_000,
            encoder_bits_per_second: 3_000_000,
        },
        Carrier::Onion => Capacity {
            total_bytes_per_second: 120_000,
            video_bytes_per_second: 30_000,
            encoder_bits_per_second: 96_000,
        },
        Carrier::FastOnion => Capacity {
            total_bytes_per_second: 900_000,
            video_bytes_per_second: 820_000,
            encoder_bits_per_second: 3_000_000,
        },
    }
}

enum Next {
    Send(Packet),
    Wait(Duration),
}
#[derive(Default)]
struct Queue {
    priority: VecDeque<Packet>,
    video: VecDeque<Packet>,
    stopped: bool,
    carrier: Carrier,
    lanes: Lanes,
}
impl Queue {
    fn lane(&mut self, priority: bool) -> &mut VecDeque<Packet> {
        if priority {
            &mut self.priority
        } else {
            &mut self.video
        }
    }

    fn next(&mut self, total: &mut Budget, video: &mut Budget, now: Instant) -> Next {
        let priority = !self.priority.is_empty();
        let carrier = self.carrier;
        let Some(packet) = self.lane(priority).front() else {
            return Next::Wait(MAX_QUEUE_AGE);
        };
        let bytes = carrier.cost(packet.bytes.len());
        let age = now.saturating_duration_since(packet.queued);
        if age >= MAX_QUEUE_AGE {
            self.lane(priority).pop_front();
            self.lanes.count(priority, Cause::Aged);
            return Next::Wait(Duration::ZERO);
        }
        let limits = capacity(self.carrier);
        total.rate = limits.total_bytes_per_second;
        video.rate = limits.video_bytes_per_second;
        let mut wait = total.delay(bytes, now);
        if !priority {
            wait = wait.max(video.delay(bytes, now));
        }
        if !wait.is_zero() {
            return Next::Wait(wait.min(MAX_QUEUE_AGE - age));
        }
        total.available -= bytes as f64;
        if !priority {
            video.available -= bytes as f64;
        }
        Next::Send(self.lane(priority).pop_front().unwrap())
    }
}
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}
impl Shared {
    fn enqueue(&self, peer: &AccountId, nonce: &[u8], packet: &[u8], priority: bool) {
        if nonce.len() != 16 {
            return;
        }
        let mut queue = self.queue.lock().unwrap_or_else(|error| error.into_inner());
        if packet.len() > super::library::MAX_PACKET {
            queue.lanes.count(priority, Cause::TooLarge);
            return;
        }
        let mut bytes = b"MCN1".to_vec();
        bytes.extend(nonce);
        bytes.extend(packet);
        let full = if priority {
            queue.priority.len() >= PRIORITY_LANE_CAPACITY
        } else {
            queue.video.len() >= VIDEO_LANE_CAPACITY
        };
        if full {
            queue.lanes.count(priority, Cause::Full);
        }
        let lane = queue.lane(priority);
        if full {
            lane.pop_front();
        }
        lane.push_back(Packet {
            peer: peer.clone(),
            priority,
            bytes,
            queued: Instant::now(),
        });
        self.changed.notify_one();
    }
}
/// Paces every call's outgoing packets to Moss on a thread of its own, and
/// links each call's engine to Moss in both directions.
pub(crate) struct Sender {
    shared: Arc<Shared>,
    transport: Arc<dyn DmTransport>,
}

impl Sender {
    pub fn new(transport: Arc<dyn DmTransport>) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            changed: Condvar::new(),
        });
        let worker = shared.clone();
        let sending = transport.clone();
        std::thread::spawn(move || send_loop(worker, sending));
        Self { shared, transport }
    }

    /// The wire of one call with `peer`, whose packets carry `nonce`.
    pub fn link(&self, peer: &AccountId, nonce: &[u8]) -> Box<dyn Wire> {
        Box::new(Link {
            shared: self.shared.clone(),
            transport: self.transport.clone(),
            channel: call_packet_channel(peer),
            peer: peer.clone(),
            nonce: nonce.to_vec(),
        })
    }

    /// Starts a new call: the last call's packets and drops are gone.
    pub fn reset(&self) {
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        queue.priority.clear();
        queue.video.clear();
        queue.lanes = Lanes::default();
    }
    pub fn carrier(&self, carrier: Carrier) {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .carrier = carrier;
        self.shared.changed.notify_one();
    }
    /// Every packet this call dropped before Moss carried it.
    pub fn dropped(&self) -> u64 {
        self.lanes().dropped()
    }

    /// Each lane's depth now and its drops by cause since the call started.
    pub fn lanes(&self) -> Lanes {
        let queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        Lanes {
            audio: Lane {
                queued: queue.priority.len(),
                ..queue.lanes.audio
            },
            video: Lane {
                queued: queue.video.len(),
                ..queue.lanes.video
            },
        }
    }
}
impl Drop for Sender {
    fn drop(&mut self) {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .stopped = true;
        self.shared.changed.notify_all();
    }
}

/// One call's packets: outgoing ones join the sender's queue, inbound ones
/// come from `peer`'s packet channel under this call's nonce.
struct Link {
    shared: Arc<Shared>,
    transport: Arc<dyn DmTransport>,
    channel: String,
    peer: AccountId,
    nonce: Vec<u8>,
}

impl Wire for Link {
    fn send(&mut self, packet: &[u8], priority: bool) {
        self.shared
            .enqueue(&self.peer, &self.nonce, packet, priority);
    }

    fn receive(&mut self, deliver: &mut dyn FnMut(&[u8])) {
        for message in self.transport.drain_call_packets() {
            if message.channel != self.channel {
                continue;
            }
            if let Some(packet) = unwrap(&message.payload, &self.nonce) {
                deliver(packet);
            }
        }
    }
}

fn send_loop(shared: Arc<Shared>, transport: Arc<dyn DmTransport>) {
    let started = Instant::now();
    let limits = capacity(Carrier::Relayed);
    let mut total = Budget::new(limits.total_bytes_per_second, started);
    let mut video = Budget::new(limits.video_bytes_per_second, started);
    loop {
        let mut queue = shared
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let packet = loop {
            if queue.stopped {
                return;
            }
            if queue.priority.is_empty() && queue.video.is_empty() {
                queue = shared
                    .changed
                    .wait(queue)
                    .unwrap_or_else(|error| error.into_inner());
                continue;
            }
            match queue.next(&mut total, &mut video, Instant::now()) {
                Next::Send(packet) => break packet,
                Next::Wait(wait) => {
                    queue = shared
                        .changed
                        .wait_timeout(queue, wait)
                        .unwrap_or_else(|error| error.into_inner())
                        .0;
                }
            }
        };
        drop(queue);
        if let Err(error) = transport.send_call_packet(&packet.peer, &packet.bytes) {
            let mut queue = shared
                .queue
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            refused(&mut queue.lanes, packet.priority, &error);
        }
    }
}

/// Counts a packet the transport refused, by why it did.
fn refused(lanes: &mut Lanes, priority: bool, error: &str) {
    let cause = if error == TOO_LARGE_FOR_ONION {
        Cause::TooLarge
    } else {
        Cause::Refused
    };
    lanes.count(priority, cause);
}

struct Budget {
    rate: usize,
    available: f64,
    updated: Instant,
}
impl Budget {
    fn new(rate: usize, now: Instant) -> Self {
        Self {
            rate,
            available: 0.0,
            updated: now,
        }
    }
    fn delay(&mut self, bytes: usize, now: Instant) -> Duration {
        self.available = (self.available
            + now.duration_since(self.updated).as_secs_f64() * self.rate as f64)
            .min(self.rate as f64 * 0.1);
        self.updated = now;
        if self.available < bytes as f64 {
            return Duration::from_secs_f64((bytes as f64 - self.available) / self.rate as f64);
        }
        Duration::ZERO
    }
}

pub(crate) fn unwrap<'a>(bytes: &'a [u8], nonce: &[u8]) -> Option<&'a [u8]> {
    (bytes.len() >= 27 && bytes.len() <= 2027 && &bytes[..4] == b"MCN1" && &bytes[4..20] == nonce)
        .then(|| &bytes[20..])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_call_nonce_and_oversized_packets_never_reach_the_engine() {
        let bytes = [b"MCN1".as_slice(), &[9; 16], b"MV1abcd"].concat();
        assert_eq!(unwrap(&bytes, &[9; 16]), Some(b"MV1abcd".as_slice()));
        assert!(unwrap(&bytes, &[8; 16]).is_none());
        assert!(unwrap(&bytes[..26], &[9; 16]).is_none());
        assert!(unwrap(&[0; 2028], &[9; 16]).is_none());
    }
}

#[cfg(test)]
#[path = "packet_tests.rs"]
mod packet_tests;

#[cfg(test)]
#[path = "packet_lane_tests.rs"]
mod packet_lane_tests;
