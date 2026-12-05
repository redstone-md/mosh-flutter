//! Rooms with many members (groups, orgs) behind the same route policy as
//! chats (MOSH-178, ADR 0059).
//!
//! A room is on Moss only while the user trusts every other member, has not
//! asked to be anonymous with everyone, and the room has a Moss name only
//! its members know. A room on Moss still hands a frame over Tor to a
//! member the direct path cannot reach, since trust is one-sided: that
//! member may hide from us. Any other room is never joined on Moss, so the
//! node is neither announced nor seen there, and each frame goes to every
//! member on its own: straight to its node where the route is direct, to
//! its onion otherwise.

use super::policy::{OpenRoom, Route};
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
            self.tell_tor(room, &members.members);
        }
        if self.reconcile_members(room) {
            self.rotate_address();
        }
    }

    fn tell_tor(&self, room: &str, members: &[RoomMember]) {
        for member in members {
            if let Some(onion) = member.onion {
                let counterpart = Counterpart {
                    accounts: vec![member.account.clone()],
                    onion: Some(onion),
                    trusted: false,
                    ..Default::default()
                };
                self.tor.note_counterpart(room, &counterpart);
            }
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
            (
                needs_tor,
                members,
                state.open.clone(),
                state.on_moss.clone(),
            )
        };
        // A member off Moss reaches us only at our onion.
        if needs_tor || members.members.iter().any(|member| member.off_moss) {
            self.tor.demand();
        }
        let wanted = members
            .moss_room
            .as_deref()
            .filter(|_| route == Route::Direct);
        self.dial_members(route, &members.members);
        self.move_room(room, wanted, open, on_moss)
    }

    /// Tor dials every member it may have to carry a frame to: all of them
    /// in an anonymous room, those the direct path cannot reach otherwise.
    fn dial_members(&self, route: Route, members: &[RoomMember]) {
        for member in members {
            if member.onion.is_some() && self.hidden(route, member) {
                let _ = self.tor.connect_peer(&member.account);
            }
        }
    }

    /// Puts the room on Moss under `wanted`, or takes it off. True when it
    /// just left Moss.
    fn move_room(
        &self,
        room: &str,
        wanted: Option<&str>,
        open: Option<OpenRoom>,
        on_moss: Option<String>,
    ) -> bool {
        let Some(open) = open else {
            return false;
        };
        if on_moss.as_deref() == wanted {
            return false;
        }
        if let Some(current) = &on_moss {
            self.direct.close_room(current, &open.channels, "anonymous");
            self.policy().room_mut(room).on_moss = None;
        }
        if let Some(name) = wanted {
            if self.open_on_moss(name, &open).is_ok() {
                self.policy().room_mut(room).on_moss = Some(name.to_string());
            }
        }
        on_moss.is_some() && wanted.is_none()
    }

    /// Whether Tor has to carry the room's frames to `member`: the room is
    /// anonymous, the member said it keeps the room off Moss, or the direct
    /// path cannot reach it.
    fn hidden(&self, route: Route, member: &RoomMember) -> bool {
        route == Route::Tor
            || member.off_moss
            || self.direct.reach(&member.account) == PeerTransport::None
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
        let on_moss = self
            .policy()
            .room_mut_existing(room)
            .and_then(|state| state.on_moss.clone());
        match on_moss.filter(|_| route == Route::Direct) {
            Some(name) => self.publish_on_moss(&name, &members.members, channel, payload),
            None => self.one_by_one(route, &members.members, channel, payload),
        }
    }

    /// The room on Moss, and over Tor each member Moss cannot reach.
    fn publish_on_moss(
        &self,
        name: &str,
        members: &[RoomMember],
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let direct = self.direct.publish(name, channel, payload);
        let frame = framed(channel, payload)?;
        // Every hidden member gets the frame: counting, unlike `any`, does
        // not stop at the first one carried.
        let carried = members
            .iter()
            .filter(|member| self.hidden(Route::Direct, member))
            .filter(|member| self.carry_over_tor(member, &frame))
            .count()
            > 0;
        match direct {
            Err(PublishError::NoPeers(_)) if carried => Ok(()),
            Err(PublishError::NoPeers(error)) => {
                // Nobody hears the room on Moss: the members may have left
                // it for Tor, where only a running Tor reaches them.
                self.tor.demand();
                Err(PublishError::NoPeers(error))
            }
            sent => sent,
        }
    }

    /// Each member on its own: its node where the route is direct and the
    /// node is known, its onion otherwise.
    fn one_by_one(
        &self,
        route: Route,
        members: &[RoomMember],
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let frame = framed(channel, payload)?;
        let carried = members.iter().fold(false, |carried, member| {
            let direct = route == Route::Direct
                && self
                    .direct
                    .send_to_peer_frame(&member.account, &frame)
                    .is_ok();
            direct || self.carry_over_tor(member, &frame) || carried
        });
        if carried {
            return Ok(());
        }
        self.tor.demand();
        Err(PublishError::NoPeers(NO_TOR_STREAM.to_string()))
    }

    /// A frame for `members` alone, on the route they would give a room.
    pub(super) fn hand_to_members(
        &self,
        room: &str,
        members: &RoomMembers,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let route = self
            .policy()
            .members_route(members, self.settings.always_anonymous());
        self.tell_tor(room, &members.members);
        self.dial_members(route, &members.members);
        self.one_by_one(route, &members.members, channel, payload)
    }

    /// Hands the frame to the member's live Tor stream, if it has one.
    fn carry_over_tor(&self, member: &RoomMember, frame: &[u8]) -> bool {
        self.tor.reach(&member.account) != PeerTransport::None
            && self.tor.send_to_peer_frame(&member.account, frame).is_ok()
    }
}

fn framed(channel: &str, payload: &[u8]) -> Result<Vec<u8>, PublishError> {
    crate::stream_transport::frame_for_channel(channel, payload)
        .ok_or_else(|| PublishError::Other("could not frame the payload".to_string()))
}
