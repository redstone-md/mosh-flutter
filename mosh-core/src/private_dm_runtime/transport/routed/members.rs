//! Rooms with many members (groups, orgs) behind the same route policy as
//! chats (MOSH-178, ADR 0059).
//!
//! A room is on Moss only while the user trusts every other member and has
//! not asked to be anonymous with everyone. Otherwise it never touches Moss:
//! it is not joined, so the node is neither announced nor seen there, and
//! each frame goes to every member's onion on its own Tor stream. A room on
//! Moss still hands a frame over Tor to a member the direct path cannot
//! reach, since trust is one-sided: that member may hide from us.

use super::policy::Route;
use super::{RoutedDmTransport, NO_TOR_STREAM, TRUSTED_GRACE};
use crate::private_dm_runtime::transport::{
    Counterpart, DmTransport, PeerTransport, PublishError, RoomMember, RoomMembers,
};

impl RoutedDmTransport {
    pub(super) fn has_members(&self, room: &str) -> bool {
        self.policy().members(room).is_some()
    }

    /// Records the members and follows the route they give. A room that
    /// had to leave Moss for them moves the node, so a member that heard it
    /// there cannot find it again.
    pub(super) fn describe_members(&self, room: &str, members: &RoomMembers) {
        let changed = {
            let mut policy = self.policy();
            let state = policy.room_mut(room);
            let changed = state.members.as_ref() != Some(members);
            state.members = Some(members.clone());
            changed
        };
        if changed {
            for member in &members.members {
                self.tell_tor(room, member);
            }
        }
        if self.reconcile_members(room) {
            self.rotate_address();
        }
    }

    fn tell_tor(&self, room: &str, member: &RoomMember) {
        if let Some(onion) = member.onion {
            let counterpart = Counterpart {
                accounts: vec![member.account.clone()],
                onion: Some(onion),
                trusted: false,
            };
            self.tor.note_counterpart(room, &counterpart);
        }
    }

    /// Opens or leaves the room on Moss to match its route, and dials the
    /// members Tor has to carry it to. True when the room just left Moss.
    pub(super) fn reconcile_members(&self, room: &str) -> bool {
        let route = self.room_route(room);
        let (needs_tor, members, open, on_moss) = {
            let mut policy = self.policy();
            let Some(members) = policy.members(room).cloned() else {
                return false;
            };
            let needs_tor = policy.needs_tor(room, route, (self.clock)(), TRUSTED_GRACE);
            let Some(state) = policy.room_mut_existing(room) else {
                return false;
            };
            (needs_tor, members, state.open.clone(), state.on_moss)
        };
        if needs_tor {
            self.tor.demand();
        }
        self.dial_members(route, &members);
        self.move_room(room, route, open, on_moss)
    }

    /// Tor dials every member of an anonymous room, and in a room on Moss
    /// those the direct path cannot reach.
    fn dial_members(&self, route: Route, members: &RoomMembers) {
        for member in &members.members {
            if member.onion.is_some() && self.hidden(route, member) {
                let _ = self.tor.connect_peer(&member.account);
            }
        }
    }

    fn move_room(
        &self,
        room: &str,
        route: Route,
        open: Option<super::policy::OpenRoom>,
        on_moss: bool,
    ) -> bool {
        match (route, open, on_moss) {
            (Route::Direct, Some(open), false) => {
                if self.open_on_moss(room, &open).is_ok() {
                    self.policy().room_mut(room).on_moss = true;
                }
                false
            }
            (Route::Tor, Some(open), true) => {
                self.direct.close_room(room, &open.channels, "anonymous");
                self.policy().room_mut(room).on_moss = false;
                true
            }
            _ => false,
        }
    }

    /// Whether Tor has to carry the room's frames to `member`.
    fn hidden(&self, route: Route, member: &RoomMember) -> bool {
        route == Route::Tor || self.direct.reach(&member.account) == PeerTransport::None
    }

    /// A frame of a room with many members. "No peers" only when nobody,
    /// on any path, took it, so a text waits in the outbox.
    pub(super) fn publish_to_members(
        &self,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let members = self.policy().members(room).cloned().unwrap_or_default();
        let route = self.room_route(room);
        let direct = match route {
            Route::Direct => Some(self.direct.publish(room, channel, payload)),
            Route::Tor => None,
        };
        let hidden = members
            .members
            .iter()
            .filter(|member| self.hidden(route, member));
        let carried = self.carry_over_tor(hidden, channel, payload)?;
        if matches!(direct, Some(Err(PublishError::NoPeers(_)))) && !carried {
            // Nobody hears the room on Moss: the members may have left it
            // for Tor, where only a running Tor reaches them.
            self.tor.demand();
        }
        match direct {
            Some(Err(PublishError::NoPeers(_))) | None if carried => Ok(()),
            Some(sent) => sent,
            None => Err(PublishError::NoPeers(NO_TOR_STREAM.to_string())),
        }
    }

    /// Hands the frame to each member's live Tor stream. True when at least
    /// one took it.
    fn carry_over_tor<'a>(
        &self,
        members: impl Iterator<Item = &'a RoomMember>,
        channel: &str,
        payload: &[u8],
    ) -> Result<bool, PublishError> {
        let frame = crate::stream_transport::frame_for_channel(channel, payload)
            .ok_or_else(|| PublishError::Other("could not frame the payload".to_string()))?;
        let mut carried = false;
        for member in members {
            if self.tor.reach(&member.account) == PeerTransport::None {
                continue;
            }
            carried |= self.tor.send_to_peer_frame(&member.account, &frame).is_ok();
        }
        Ok(carried)
    }
}
