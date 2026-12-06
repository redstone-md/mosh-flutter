//! Rooms with one counterpart (chats) behind the route policy (MOSH-175).
//!
//! An anonymous chat's room is never opened on Moss: its frames go to the
//! counterpart's onion. A trusted one is on Moss and falls back to Tor.

use super::policy::{Party, Route};
use super::{framed, RoutedDmTransport, NO_TOR_STREAM, TRUSTED_GRACE};
use crate::private_dm_runtime::transport::Counterpart;
use crate::private_dm_runtime::transport::NodeAddressing;
use crate::private_dm_runtime::transport::{PeerTransport, PublishError};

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
        self.tor
            .send_to_peer_frame(&peer, &framed(channel, payload)?)
            .map_err(PublishError::NoPeers)
    }

    /// Opens or closes `room` on Moss to match its route, and asks the
    /// path the route allows to reach the counterpart.
    pub(super) fn reconcile(&self, room: &str) {
        let _serial = self.reconciling();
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
                policy.room_mut(room).party = Some(Party::Counterpart(counterpart.clone()));
            }
        }
        for (room, counterpart) in chats {
            self.tor.note_counterpart(room, counterpart);
        }
        let rooms: Vec<String> = chats.iter().map(|(room, _)| room.clone()).collect();
        self.follow_trust(&rooms);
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
}
