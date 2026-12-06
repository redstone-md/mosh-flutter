//! The rooms a node announces itself in hear where it runs (ADR 0059).
//!
//! The node's network id is new with every node, so the members of its rooms
//! (group peers, an org, own devices, a trusted chat) cannot know it. A
//! public channel never opts in: the claim names the account (see
//! `channel_runtime::pseudonym`). A room's owner opts in with
//! [`MossNode::announce_in`]; a DM room is on
//! Moss only while its contact is trusted. While a node
//! lives, a thread signs its current address with the account key and
//! publishes it on [`ADDRESS_CHANNEL`] in each such room:
//! at once in a new room or after the node moved, again when a member moved
//! or appeared, and every [`REFRESH_MS`] for members who joined since. A room
//! nobody hears yet is retried with a doubling pause, so a quiet room costs a
//! few publications, not one a second.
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
    /// Lets the members of joined `room` hear where this node runs, now
    /// and after every move, until the room is left.
    pub fn announce_in(&self, room: &str) {
        self.native
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .registrations
            .announced
            .insert(room.to_string());
    }

    /// Leaving a room ends its announcements; the subscription goes first,
    /// while the room key can still resolve it.
    pub(super) fn stop_announcing(&self, room: &str) -> Result<(), MossFfiError> {
        let listening = self
            .native
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .registrations
            .subscriptions
            .contains(&(room.to_string(), ADDRESS_CHANNEL.to_string()));
        if listening {
            self.unsubscribe_room(room, ADDRESS_CHANNEL)?;
        }
        self.quiet_in(room);
        Ok(())
    }

    /// Stops telling joined `room` where this node runs while it still
    /// hears the addresses its members announce there.
    pub fn quiet_in(&self, room: &str) {
        self.native
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .registrations
            .announced
            .remove(room);
    }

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

    /// Whether the node is in `room` and tells it where the node runs.
    #[cfg(test)]
    pub(crate) fn announces_in(&self, room: &str) -> bool {
        self.address_rooms()
            .0
            .iter()
            .any(|announced| announced == room)
    }

    /// The announced rooms, and those already listening for addresses.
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
        let rooms = registrations
            .announced
            .intersection(&registrations.rooms)
            .cloned()
            .collect();
        (rooms, listening)
    }
}
