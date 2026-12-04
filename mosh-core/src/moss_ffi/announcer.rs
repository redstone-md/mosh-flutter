//! Every room a node joined hears where it runs (ADR 0059).
//!
//! The node's network id is new with every node, so the members of its rooms
//! (channel and group peers, an org, a trusted chat, own devices) cannot know
//! it. While a node lives, a thread signs its current address with the
//! account key and publishes it on [`ADDRESS_CHANNEL`] in each joined room:
//! at once in a new room or after the node moved, again when a member moved
//! or appeared, and every [`REFRESH_MS`] for members who joined since. A room
//! nobody hears yet is retried with a doubling pause, so a quiet room costs a
//! few publications, not one a second. Rooms of the anonymous kind are not
//! joined rooms and never hear it.
use super::*;
use crate::node_addresses::{take_answer_due, NodeAddress, SignedAddress, ADDRESS_CHANNEL};
use std::collections::HashMap;
use std::sync::Weak;

const TICK: Duration = Duration::from_secs(1);
const REFRESH_MS: u64 = 20_000;

/// Keeps `node` announcing until the last reference to it is gone.
pub fn announce_while_alive(node: &Arc<MossNode>) {
    let node: Weak<MossNode> = Arc::downgrade(node);
    let spawned = std::thread::Builder::new()
        .name("moss-announcer".into())
        .spawn(move || {
            let mut told = HashMap::new();
            while let Some(node) = node.upgrade() {
                node.announce(&mut told, take_answer_due(), crate::conversation::now_ms());
                drop(node);
                std::thread::sleep(TICK);
            }
        });
    if let Err(error) = spawned {
        crate::diagnostics_log::write(
            crate::diagnostics_log::LogLevel::Warn,
            crate::diagnostics_log::kinds::ROOM,
            "announcer",
            &format!("rooms will not hear where this node runs: {error}"),
        );
    }
}

/// What a room was last offered, and when it is offered again.
struct Attempt {
    address: NodeAddress,
    next_ms: u64,
    failures: u32,
}

impl Attempt {
    fn due(&self, address: &NodeAddress, now: u64) -> bool {
        self.address != *address || now >= self.next_ms
    }

    /// The attempt after one that `published` or not, made at `now`.
    fn after(previous: Option<&Self>, address: NodeAddress, published: bool, now: u64) -> Self {
        let failures = match (published, previous) {
            (true, _) => 0,
            (false, Some(previous)) if previous.address == address => previous.failures + 1,
            (false, _) => 1,
        };
        let pause = match failures {
            0 => REFRESH_MS,
            failures => (1_000u64 << failures.min(5)).min(REFRESH_MS),
        };
        Self {
            address,
            next_ms: now + pause,
            failures,
        }
    }
}

type Told = HashMap<String, Attempt>;

impl MossNode {
    fn announce(&self, told: &mut Told, answer: bool, now: u64) {
        let Some(address) = self.network_address() else {
            return;
        };
        let (rooms, listening) = self.address_rooms();
        told.retain(|room, _| rooms.contains(room));
        let Ok(payload) =
            serde_json::to_vec(&SignedAddress::sign(self.account_signer(), address.clone()))
        else {
            return;
        };
        for room in rooms {
            let previous = told.get(&room);
            if !answer && previous.is_some_and(|attempt| !attempt.due(&address, now)) {
                continue;
            }
            let published = (listening.contains(&room)
                || self.subscribe_room(&room, ADDRESS_CHANNEL).is_ok())
                && self.publish_room(&room, ADDRESS_CHANNEL, &payload).is_ok();
            let attempt = Attempt::after(previous, address.clone(), published, now);
            told.insert(room, attempt);
        }
    }

    /// The joined rooms, and those already listening for addresses.
    fn address_rooms(&self) -> (Vec<String>, Vec<String>) {
        let state = self
            .native
            .read()
            .unwrap_or_else(|error| error.into_inner());
        let registrations = &state.registrations;
        let listening = registrations
            .subscriptions
            .iter()
            .filter(|(_, channel)| channel == ADDRESS_CHANNEL)
            .map(|(room, _)| room.clone())
            .collect();
        (registrations.rooms.iter().cloned().collect(), listening)
    }
}
