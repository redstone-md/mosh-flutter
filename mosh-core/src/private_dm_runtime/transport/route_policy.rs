//! What a transport with a route policy is told about the people behind a
//! room, and what it decides from that (ADR 0058, ADR 0059). Only the routed
//! transport has one; [`super::DmTransport::route_policy`] reaches it, and
//! the methods on `dyn DmTransport` below answer for a transport without one.
use super::{Counterpart, DmTransport, PublishError, RoomMember, RoomMembers};
use crate::account_id::AccountId;
use std::collections::BTreeSet;

/// The contacts this device's siblings keep off Moss: each of the user's
/// devices trusts a contact only while none of them holds it back
/// (ADR 0059).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiblingHolds {
    /// A sibling linked before this device has not said yet, so every
    /// contact is held back.
    Unknown,
    /// The accounts some sibling holds back.
    Known(BTreeSet<AccountId>),
}

impl Default for SiblingHolds {
    fn default() -> Self {
        Self::Known(BTreeSet::new())
    }
}

impl SiblingHolds {
    /// Whether no sibling holds back any of `contact`'s accounts.
    pub fn let_through<'a>(&self, mut contact: impl Iterator<Item = &'a AccountId>) -> bool {
        match self {
            Self::Unknown => contact.next().is_none(),
            Self::Known(held) => contact.all(|account| !held.contains(account)),
        }
    }
}

pub trait RoutePolicy {
    /// Who the counterparts of many chats are, told at once: no chat takes
    /// a route before all of them are known, so a trusted chat never goes
    /// direct while a chat that does not trust the same contact is still
    /// untold. A restart describes every chat this way before it opens
    /// their rooms.
    fn note_counterparts(&self, chats: &[(String, Counterpart)]);

    /// Who the other members of a room with many members are. Called
    /// before every outbound frame of the room, like
    /// [`DmTransport::note_counterpart`] for a chat. Such a room stays off
    /// the direct path unless every member is trusted.
    fn note_members(&self, room: &str, members: &RoomMembers);

    /// Which installations are this user's own other devices, from the
    /// device roster. They are trusted in every room; one that leaves the
    /// roster loses that, and the node moves.
    fn note_own_devices(&self, devices: &[AccountId]);

    /// Which contacts this device's siblings hold back. None of them is
    /// trusted here either, as if a chat here held it back (ADR 0059).
    fn follow_siblings(&self, holds: SiblingHolds);

    /// The contacts this device's own chats hold back: some chat names
    /// them and does not trust them. What siblings hold back is not part
    /// of it, so a contact trusted again is let through on every device.
    fn contacts_held_back(&self) -> BTreeSet<AccountId>;

    /// Where the other devices in a chat's room answer over Tor, from their
    /// signed claims: the counterpart's linked devices and our own. Each
    /// device is its own onion service (MOSH-178).
    fn note_device_onions(&self, room: &str, devices: &[RoomMember]);

    /// Hands one frame of `room` to `members` alone, never through a room
    /// on Moss: an admission or a directed reply to someone who may not be
    /// in it yet. Each member is reached the way it is trusted.
    fn send_to_members(
        &self,
        room: &str,
        members: &RoomMembers,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError>;

    /// Whether `room` goes through Tor only, so nothing else sent for its
    /// conversation, its wakes included, may show this installation's
    /// address.
    fn tor_only(&self, room: &str) -> bool;
}

/// The route policy's answers, with what a transport without one does: it
/// ignores what it is told, holds no contact back, publishes a directed
/// frame in the room and is never Tor only.
impl dyn DmTransport + '_ {
    pub fn note_counterparts(&self, chats: &[(String, Counterpart)]) {
        match self.route_policy() {
            Some(policy) => policy.note_counterparts(chats),
            None => {
                for (room, counterpart) in chats {
                    self.note_counterpart(room, counterpart);
                }
            }
        }
    }

    pub fn note_members(&self, room: &str, members: &RoomMembers) {
        if let Some(policy) = self.route_policy() {
            policy.note_members(room, members);
        }
    }

    pub fn note_own_devices(&self, devices: &[AccountId]) {
        if let Some(policy) = self.route_policy() {
            policy.note_own_devices(devices);
        }
    }

    pub fn follow_siblings(&self, holds: SiblingHolds) {
        if let Some(policy) = self.route_policy() {
            policy.follow_siblings(holds);
        }
    }

    pub fn contacts_held_back(&self) -> BTreeSet<AccountId> {
        (self.route_policy()).map_or_else(BTreeSet::new, |policy| policy.contacts_held_back())
    }

    pub fn note_device_onions(&self, room: &str, devices: &[RoomMember]) {
        if let Some(policy) = self.route_policy() {
            policy.note_device_onions(room, devices);
        }
    }

    pub fn send_to_members(
        &self,
        room: &str,
        members: &RoomMembers,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        match self.route_policy() {
            Some(policy) => policy.send_to_members(room, members, channel, payload),
            None => self.publish(room, channel, payload),
        }
    }

    pub fn tor_only(&self, room: &str) -> bool {
        self.route_policy()
            .is_some_and(|policy| policy.tor_only(room))
    }
}
