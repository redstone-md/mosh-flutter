//! Rooms with one counterpart (chats) behind the route policy (MOSH-175).
//!
//! An anonymous chat's room is never opened on Moss: its frames go to the
//! counterpart's onion. A trusted one is on Moss and falls back to Tor.

use super::policy::{OpenRoom, Route};
use super::{RoutedDmTransport, NO_TOR_STREAM, TRUSTED_GRACE};
use crate::private_dm_runtime::transport::NodeAddressing;
use crate::private_dm_runtime::transport::{ChatRoom, Counterpart};
use crate::private_dm_runtime::transport::{PeerTransport, PublishError};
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
    /// A room frame, carried to the room's counterpart over Tor.
    pub(super) fn publish_over_tor(
        &self,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let no_stream = || PublishError::NoPeers(NO_TOR_STREAM.to_string());
        let peer = self
            .policy()
            .counterpart_account(room)
            .ok_or_else(no_stream)?;
        if self.tor_reach(&peer) == PeerTransport::None {
            return Err(no_stream());
        }
        let frame = crate::stream_transport::frame_for_channel(channel, payload)
            .ok_or_else(|| PublishError::Other("could not frame the payload".to_string()))?;
        self.tor
            .send_to_peer_frame(&peer, &frame)
            .map_err(PublishError::NoPeers)
    }

    /// Opens or closes `room` on Moss to match its route, and asks the
    /// path the route allows to reach the counterpart.
    pub(super) fn reconcile(&self, room: &str) {
        if self.has_members(room) {
            self.reconcile_members(room);
            return;
        }
        let route = self.room_route(room);
        if self
            .policy()
            .needs_tor(room, route, (self.clock)(), TRUSTED_GRACE)
        {
            self.tor.demand();
        }
        let (open, peer) = {
            let mut policy = self.policy();
            let peer = policy.counterpart_account(room);
            let Some(state) = policy.room_mut_existing(room) else {
                return;
            };
            let request = peer.clone().map(|peer| (route, peer));
            let ask = request.is_some() && state.asked != request;
            if ask {
                state.asked = request;
            }
            (state.open.clone(), peer.filter(|_| ask))
        };
        if let Some(peer) = &peer {
            if route == Route::Direct {
                let _ = self.direct.connect_peer(peer);
            }
            if self.tor.connect_peer(peer).is_err() {
                // No onion yet: ask again once the session learns one.
                self.policy().room_mut(room).asked = None;
            }
        }
        if let Some(open) = open {
            self.sync_chat_rooms(room, route == Route::Direct, &open);
        }
    }

    /// Every chat's counterpart first, then each chat's route: a route
    /// judged before a sibling chat is known could open a trusted chat on
    /// Moss that its untrusted sibling holds back. A chat whose route then
    /// takes it off Moss moves the node, as in [`Self::follow_contact`].
    pub(super) fn describe_chats(&self, chats: &[(String, Counterpart)]) {
        {
            let mut policy = self.policy();
            for (room, counterpart) in chats {
                policy.room_mut(room).counterpart = Some(counterpart.clone());
            }
        }
        let mut left = false;
        for (room, counterpart) in chats {
            self.tor.note_counterpart(room, counterpart);
            let was = self.on_moss(room);
            self.reconcile(room);
            left |= was && !self.on_moss(room);
        }
        if left {
            self.rotate_address();
        }
    }

    /// The other chats follow at once what `room`'s counterpart changed of
    /// its contact's trust. One that had to leave Moss moves the node: the
    /// contact heard it there and must not find it again (ADR 0059).
    pub(super) fn follow_contact(&self, room: &str) {
        let chats = self.policy().other_chats(room);
        self.follow_trust(&chats);
    }

    /// `rooms` follow a change of who is trusted. One that had to leave
    /// Moss moves the node.
    pub(super) fn follow_trust(&self, rooms: &[String]) {
        let left = rooms.iter().fold(false, |left, chat| {
            let was = self.on_moss(chat);
            self.reconcile(chat);
            left || (was && !self.on_moss(chat))
        });
        if left {
            self.rotate_address();
        }
    }

    fn on_moss(&self, room: &str) -> bool {
        self.policy()
            .room_mut_existing(room)
            .is_some_and(|state| state.on_moss.is_some())
    }

    /// Opens and closes the chat's Moss rooms to match what its session
    /// described: none off the direct path. A chat that just moved keeps
    /// hearing the invited room for the grace, since its counterpart may
    /// still speak there until it heard the move, but no longer tells that
    /// room where its node runs.
    fn sync_chat_rooms(&self, room: &str, direct: bool, open: &OpenRoom) {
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
            .counterpart
            .as_ref()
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
            .collect::<std::collections::BTreeSet<_>>();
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
