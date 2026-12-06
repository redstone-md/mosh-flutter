//! Frames for a room's members: in the room on Moss, one by one, or over Tor to those it hides from.

use super::*;

impl RoutedDmTransport {
    /// A frame of a room with many members. "No peers" only when nobody,
    /// on any path, took it, so a text waits in the outbox.
    pub(in super::super) fn publish_to_members(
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
    pub(in super::super) fn hand_to_members(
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
