//! Where an inbound moss frame is filed the moment it arrives.
//!
//! One process-global queue used to hold every frame for every kind, and each
//! runtime read it by taking the whole thing, keeping the frames whose channel
//! it recognised, and putting the rest back. Three kinds, three copies of that
//! dance, none of it atomic: between one runtime's take and its put-back,
//! another runtime could take, process and return frames of its own, so the
//! first runtime's leftovers came back to the queue behind newer arrivals and
//! were read out of order. Until 0.7.4 each conversation had its own node and
//! those drains rarely overlapped; now one node carries every conversation, so
//! they overlap by design.
//!
//! So the queue is split by owner instead. A kind registers what it recognises
//! once, the moss callback files each frame under the owner that claims it,
//! and a drain takes only its own — no filtering, no leftovers, no shared
//! state to race over. Order within an owner is now a property of the
//! structure rather than of timing.
//!
//! What a channel is called stays with the kind that names it (ADR 0019): the
//! claim is a closure the kind supplies, not a table this module keeps.

use std::sync::Mutex;

use crate::moss_ffi::MossReceivedMessage;

/// Frames nobody claims still have to go somewhere: `drain_all` is how tests
/// reset the world and how `wait_for_payload` reads a raw publish, so silently
/// dropping them would make both lie. They are bounded because nothing else
/// ever reads them — an unbounded tail is a leak that only shows up after
/// hours of running.
const UNCLAIMED_CAP: usize = 256;

type Claim = Box<dyn Fn(&str) -> bool + Send + Sync>;

struct Slot {
    claim: Claim,
    queue: Vec<MossReceivedMessage>,
    limits: Option<(usize, usize)>,
}

/// Every owner's queue, plus the bounded tail that holds what no owner
/// claimed. The process keeps one in `SLOTS`; an owner is its index here.
struct Slots {
    unclaimed: Vec<MossReceivedMessage>,
    owners: Vec<Slot>,
}

impl Slots {
    const fn new() -> Self {
        Self {
            unclaimed: Vec::new(),
            owners: Vec::new(),
        }
    }

    fn register(&mut self, claim: Claim, limits: Option<(usize, usize)>) -> usize {
        self.owners.push(Slot {
            claim,
            queue: Vec::new(),
            limits,
        });
        self.owners.len() - 1
    }

    /// Files one frame under the first owner that claims it, or in the tail.
    fn deliver(&mut self, message: MossReceivedMessage) {
        let owner = self
            .owners
            .iter_mut()
            .find(|slot| (slot.claim)(&message.channel));
        match owner {
            Some(slot) => {
                if let Some((capacity, max_payload)) = slot.limits {
                    if message.payload.len() > max_payload {
                        return;
                    }
                    if slot.queue.len() >= capacity {
                        slot.queue.remove(0);
                    }
                }
                slot.queue.push(message);
            }
            None => {
                if self.unclaimed.len() >= UNCLAIMED_CAP {
                    self.unclaimed.remove(0);
                }
                self.unclaimed.push(message);
            }
        }
    }

    fn drain(&mut self, owner: usize) -> Vec<MossReceivedMessage> {
        std::mem::take(&mut self.owners[owner].queue)
    }

    /// The tail first, then each owner in registration order.
    fn drain_all(&mut self) -> Vec<MossReceivedMessage> {
        let mut all = std::mem::take(&mut self.unclaimed);
        for slot in &mut self.owners {
            all.append(&mut slot.queue);
        }
        all
    }
}

static SLOTS: Mutex<Slots> = Mutex::new(Slots::new());

fn slots() -> std::sync::MutexGuard<'static, Slots> {
    // A panicking claim would poison this, and every later frame in the
    // process would be lost. The queue is plain data, so taking it back is
    // safe and infinitely better than going deaf.
    SLOTS.lock().unwrap_or_else(|p| p.into_inner())
}

/// One owner's queue. A kind registers once for the whole process and keeps
/// the handle; two runtimes of the same kind (two peers inside one test) share
/// it, exactly as they shared the single global queue before.
pub struct Inbox(usize);

/// Claims every channel `claim` recognises. Register before the node that
/// could deliver those frames is started — a frame that arrives before its
/// owner exists lands in the unclaimed tail and no drain will ever see it.
pub fn register(claim: impl Fn(&str) -> bool + Send + Sync + 'static) -> Inbox {
    Inbox(slots().register(Box::new(claim), None))
}

/// Media owners bound both queue depth and individual packet bytes.
pub fn register_bounded(
    claim: impl Fn(&str) -> bool + Send + Sync + 'static,
    capacity: usize,
    max_payload: usize,
) -> Inbox {
    assert!(capacity > 0 && max_payload > 0);
    Inbox(slots().register(Box::new(claim), Some((capacity, max_payload))))
}

/// Files one frame under the first owner that claims it. Runs on the moss
/// callback thread, so it does no work beyond a claim check and a push.
pub fn deliver(message: MossReceivedMessage) {
    slots().deliver(message);
}

impl Inbox {
    /// Takes everything this owner has, oldest first.
    pub fn drain(&self) -> Vec<MossReceivedMessage> {
        slots().drain(self.0)
    }
}

/// Everything every owner holds, plus what nobody claimed. This is a reset,
/// not a read: whoever calls it takes frames their owners will never see.
pub fn drain_all() -> Vec<MossReceivedMessage> {
    slots().drain_all()
}

#[cfg(test)]
mod tests;
