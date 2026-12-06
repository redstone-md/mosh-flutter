//! The Moss rooms a trusted chat is open under (MOSH-175): the room it
//! speaks in, the one it hears, and the invited room it lingers in for the
//! grace after a move.

use super::policy::OpenRoom;
use super::{RoutedDmTransport, TRUSTED_GRACE};
use crate::private_dm_runtime::transport::{ChatRoom, PublishError};
use std::collections::BTreeSet;

/// The Moss rooms a chat wants open against the ones it has.
struct ChatRoomPlan {
    wanted: BTreeSet<String>,
    current: BTreeSet<String>,
    /// The room the chat's frames go to.
    speak: Option<String>,
    /// The invited room stays open only to hear out the grace.
    lingering: bool,
}

impl RoutedDmTransport {
    /// Opens and closes the chat's Moss rooms to match what its session
    /// described: none off the direct path. A chat that just moved keeps
    /// hearing the invited room for the grace, since its counterpart may
    /// still speak there until it heard the move, but no longer tells that
    /// room where its node runs.
    pub(super) fn sync_chat_rooms(&self, room: &str, direct: bool, open: &OpenRoom) {
        let plan = self.plan_chat_rooms(room, direct);
        for gone in plan.current.difference(&plan.wanted) {
            self.direct.close_room(gone, &open.channels, "moved");
        }
        let mut opened: BTreeSet<String> =
            plan.current.intersection(&plan.wanted).cloned().collect();
        for name in plan.wanted.difference(&plan.current) {
            if self.open_on_moss(name, open).is_ok() {
                opened.insert(name.clone());
            }
        }
        if plan.lingering && opened.contains(room) {
            self.direct.quiet_room(room);
        }
        let mut policy = self.policy();
        let state = policy.room_mut(room);
        state.on_moss = plan.speak.filter(|name| opened.contains(name));
        state.chat_rooms = opened;
    }

    /// The rooms the chat's session described, noting when it moved.
    fn plan_chat_rooms(&self, room: &str, direct: bool) -> ChatRoomPlan {
        let now = (self.clock)();
        let mut policy = self.policy();
        let state = policy.room_mut(room);
        let described = state
            .counterpart()
            .map(|counterpart| counterpart.moss.clone())
            .unwrap_or_default();
        if matches!(
            (&state.chat_room, &described),
            (ChatRoom::Moving(_) | ChatRoom::Invited, ChatRoom::Secret(_))
        ) {
            state.moved_at = Some(now);
        }
        state.chat_room = described.clone();
        let grace = state
            .moved_at
            .is_some_and(|moved| now.duration_since(moved) < TRUSTED_GRACE);
        let speak = described.speak(room).map(str::to_string);
        let mut wanted = BTreeSet::new();
        if direct {
            wanted.extend(speak.clone());
            wanted.extend(described.hear().map(str::to_string));
            // The grace only keeps a room still open: one this process
            // never joined or already left (a restart, a route that went
            // anonymous and back) is not joined again, so the node never
            // opens it announcing just to quiet it.
            if grace && state.chat_rooms.contains(room) {
                wanted.insert(room.to_string());
            }
        }
        ChatRoomPlan {
            lingering: direct && grace && speak.as_deref() != Some(room),
            wanted,
            speak,
            current: state.chat_rooms.clone(),
        }
    }

    /// A chat's frame on Moss, in the room it speaks in there. A chat off
    /// Moss has no peers on it, so a trusted chat falls back to Tor.
    pub(super) fn publish_chat_on_moss(
        &self,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let name = self
            .policy()
            .room_mut_existing(room)
            .and_then(|state| state.on_moss.clone())
            .ok_or_else(|| PublishError::NoPeers("the chat is off Moss".to_string()))?;
        self.direct.publish(&name, channel, payload)
    }

    /// Closes every room the chat is open under on Moss.
    pub(super) fn close_chat(&self, room: &str, channels: &[String], label: &str) {
        let state = self.policy().remove_room(room);
        let names = state
            .into_iter()
            .flat_map(|state| state.chat_rooms.into_iter().chain(state.on_moss))
            .collect::<BTreeSet<_>>();
        for name in names {
            self.direct.close_room(&name, channels, label);
        }
    }

    /// Joins `name` on Moss the way its session opened it.
    pub(super) fn open_on_moss(&self, name: &str, open: &OpenRoom) -> Result<(), String> {
        self.direct.open_room(
            name,
            &open.channels,
            open.listen_port,
            open.static_peer.clone(),
        )
    }
}
