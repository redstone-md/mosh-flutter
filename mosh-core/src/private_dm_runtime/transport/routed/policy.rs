//! Which path each room and each account may take (MOSH-175).
//!
//! The rule is all or nothing: a counterpart gets the direct path only when
//! the user trusts it and has not asked to be anonymous with everyone.
//! Everything else goes through Tor or waits. A room nobody has described
//! yet is anonymous, so a frame that leaves before its session told the
//! policy who the counterpart is cannot leak.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use super::super::{ChatRoom, Counterpart, RoomMembers, SiblingHolds};
use crate::account_id::AccountId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    /// Moss, with Tor as the fallback when Moss has no path.
    Direct,
    /// Tor only.
    Tor,
}

/// How a room was opened, kept so it can be opened on Moss later when its
/// route turns direct.
#[derive(Debug, Clone)]
pub(super) struct OpenRoom {
    pub channels: Vec<String>,
    pub listen_port: u16,
    pub static_peer: Option<String>,
}

/// Who is behind a room, as its session described it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Party {
    /// A chat's one counterpart.
    Counterpart(Counterpart),
    /// The other members of a room with many (a group, an org).
    Members(RoomMembers),
}

#[derive(Debug, Default)]
pub(super) struct RoomState {
    /// Unknown until the room's session describes it.
    pub party: Option<Party>,
    pub open: Option<OpenRoom>,
    /// The name the room is open under on Moss right now, if it is.
    pub on_moss: Option<String>,
    /// Every name a chat is open under on Moss: the one it speaks in, and
    /// while it moves the one it only hears in.
    pub chat_rooms: std::collections::BTreeSet<String>,
    /// The chat's Moss room as last applied, and when it left the invited
    /// room for the secret one in this process.
    pub chat_room: ChatRoom,
    pub moved_at: Option<Instant>,
    /// The route and counterpart the transports were last asked to reach.
    pub asked: Option<(Route, AccountId)>,
    /// When the room was first described.
    pub described_at: Option<Instant>,
    /// A frame of the room arrived over Moss: the counterpart does not
    /// hide from us.
    pub heard_directly: bool,
}

impl RoomState {
    /// Records who is behind the room. Answers whether that changed.
    pub fn describe(&mut self, party: Party) -> bool {
        let changed = self.party.as_ref() != Some(&party);
        self.party = Some(party);
        changed
    }

    pub fn counterpart(&self) -> Option<&Counterpart> {
        match &self.party {
            Some(Party::Counterpart(counterpart)) => Some(counterpart),
            _ => None,
        }
    }

    pub fn members(&self) -> Option<&RoomMembers> {
        match &self.party {
            Some(Party::Members(members)) => Some(members),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Policy {
    rooms: HashMap<String, RoomState>,
    /// This user's other installations, from the device roster. They are
    /// trusted everywhere, as the user's own.
    own_devices: HashSet<AccountId>,
    /// The contacts the user's other devices hold back.
    siblings: SiblingHolds,
}

impl Policy {
    /// Replaces the own devices: `None` when they stayed the same, else
    /// whether one of them left.
    pub fn set_own_devices(&mut self, devices: HashSet<AccountId>) -> Option<bool> {
        if self.own_devices == devices {
            return None;
        }
        let lost = self
            .own_devices
            .iter()
            .any(|device| !devices.contains(device));
        self.own_devices = devices;
        Some(lost)
    }

    /// Replaces what the siblings hold back. Answers whether that changed.
    pub fn set_sibling_holds(&mut self, holds: SiblingHolds) -> bool {
        std::mem::replace(&mut self.siblings, holds.clone()) != holds
    }

    pub fn room_mut(&mut self, room: &str) -> &mut RoomState {
        self.rooms.entry(room.to_string()).or_default()
    }

    pub fn room_ids(&self) -> Vec<String> {
        self.rooms.keys().cloned().collect()
    }

    pub fn remove_room(&mut self, room: &str) -> Option<RoomState> {
        self.rooms.remove(room)
    }

    pub fn room_mut_existing(&mut self, room: &str) -> Option<&mut RoomState> {
        self.rooms.get_mut(room)
    }

    pub fn members(&self, room: &str) -> Option<&RoomMembers> {
        self.rooms.get(room)?.members()
    }

    /// The one route a room takes: its frames, its Moss room, the node
    /// address its session shares and the path its header shows all follow
    /// it. A chat is direct only while its counterpart is trusted there and
    /// in every other chat with the same contact (ADR 0058).
    pub fn room_route(&self, room: &str, always_anonymous: bool) -> Route {
        let state = self.rooms.get(room);
        if let Some(members) = state.and_then(RoomState::members) {
            return self.members_route(members, always_anonymous);
        }
        let direct = state
            .and_then(RoomState::counterpart)
            .is_some_and(|counterpart| {
                counterpart.trusted && self.contact_trusted(&counterpart.accounts)
            });
        direct_if(direct && !always_anonymous)
    }

    /// The route frames to `members` may take, whatever room they are in.
    pub fn members_route(&self, members: &RoomMembers, always_anonymous: bool) -> Route {
        direct_if(self.trusts_all(members) && !always_anonymous)
    }

    /// A room with many members is trusted only when every member is known
    /// and each is an own device or a trusted contact: someone no chat
    /// names is a stranger.
    fn trusts_all(&self, members: &RoomMembers) -> bool {
        members.complete
            && members
                .members
                .iter()
                .all(|member| self.account_route(&member.account, false) == Route::Direct)
    }

    /// An own device always syncs directly. Any other account takes the
    /// route of its contact, and one no conversation names is a stranger
    /// and goes over Tor. Rooms with many members never count here, so a
    /// contact sharing an anonymous group keeps its own route.
    pub fn account_route(&self, account: &AccountId, always_anonymous: bool) -> Route {
        if self.own_devices.contains(account) {
            return Route::Direct;
        }
        direct_if(self.contact_trusted(std::slice::from_ref(account)) && !always_anonymous)
    }

    /// Whether the contact behind `accounts` is trusted: the chats here
    /// trust it and no sibling holds back any of its accounts.
    fn contact_trusted(&self, accounts: &[AccountId]) -> bool {
        (self.chats_contact(accounts))
            .is_some_and(|contact| self.siblings.let_through(contact.into_iter()))
    }

    /// The contact behind `accounts` as the chats here tie it together,
    /// when some chat names it and every chat naming any of its accounts
    /// trusts it. A contact is every account the chats tie together (its
    /// linked devices), so a chat that does not trust one of them takes
    /// the direct path from all. Own devices are no contact: nothing beyond
    /// them has to be trusted. A chat that names no account yet cannot be
    /// judged against the contact's other chats, so it is not trusted
    /// until it does.
    fn chats_contact<'a>(&'a self, accounts: &'a [AccountId]) -> Option<HashSet<&'a AccountId>> {
        if accounts.is_empty() {
            return None;
        }
        let mut contact: HashSet<&AccountId> = accounts
            .iter()
            .filter(|account| !self.own_devices.contains(*account))
            .collect();
        let mut named = contact.is_empty();
        loop {
            let before = contact.len();
            for counterpart in self.counterparts() {
                if !counterpart.accounts.iter().any(|a| contact.contains(a)) {
                    continue;
                }
                if !counterpart.trusted {
                    return None;
                }
                named = true;
                contact.extend(
                    (counterpart.accounts.iter()).filter(|a| !self.own_devices.contains(*a)),
                );
            }
            if contact.len() == before {
                return named.then_some(contact);
            }
        }
    }

    /// Every account a chat here names that the chats here do not trust.
    pub fn held_back(&self) -> BTreeSet<AccountId> {
        (self.counterparts())
            .flat_map(|counterpart| &counterpart.accounts)
            .filter(|account| !self.own_devices.contains(*account))
            .filter(|account| self.chats_contact(std::slice::from_ref(account)).is_none())
            .cloned()
            .collect()
    }

    fn counterparts(&self) -> impl Iterator<Item = &Counterpart> + '_ {
        self.rooms.values().filter_map(RoomState::counterpart)
    }

    /// Whether nothing sent for `room`'s conversation, its wakes included,
    /// may show this installation's address.
    pub fn tor_only(&self, room: &str, always_anonymous: bool) -> bool {
        self.room_route(room, always_anonymous) == Route::Tor
    }

    /// Whether some room needs Tor running now ([`Self::needs_tor`]), in
    /// either direction: nothing arrives for it while Tor is down.
    pub fn any_needs_tor(&mut self, always_anonymous: bool, now: Instant, grace: Duration) -> bool {
        self.room_ids().iter().any(|room| {
            let route = self.room_route(room, always_anonymous);
            self.needs_tor(room, route, now, grace)
        })
    }

    /// The chats other than `room`: their route may change with `room`'s.
    pub fn other_chats(&self, room: &str) -> Vec<String> {
        self.rooms
            .iter()
            .filter(|(name, state)| name.as_str() != room && state.counterpart().is_some())
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Whether `room` needs Tor running now. An anonymous room always does.
    /// A trusted one does once its counterpart has been silent on Moss for
    /// `grace`: trust is one-sided, and a counterpart that hides from us can
    /// reach us only at our onion.
    pub fn needs_tor(&mut self, room: &str, route: Route, now: Instant, grace: Duration) -> bool {
        let Some(state) = self
            .rooms
            .get_mut(room)
            .filter(|state| state.party.is_some())
        else {
            return false;
        };
        let described_at = *state.described_at.get_or_insert(now);
        route == Route::Tor
            || (!state.heard_directly && now.saturating_duration_since(described_at) >= grace)
    }

    /// Notes that a frame on `channel` arrived over Moss.
    pub fn heard_directly(&mut self, channel: &str) {
        let room = self.rooms.values_mut().find(|state| {
            state
                .open
                .as_ref()
                .is_some_and(|open| open.channels.iter().any(|open| open == channel))
        });
        if let Some(state) = room {
            state.heard_directly = true;
        }
    }

    /// The room's counterpart, the account a room frame goes to over Tor.
    pub fn counterpart_account(&self, room: &str) -> Option<AccountId> {
        self.rooms
            .get(room)?
            .counterpart()?
            .accounts
            .first()
            .cloned()
    }
}

fn direct_if(allowed: bool) -> Route {
    if allowed {
        Route::Direct
    } else {
        Route::Tor
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
