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

#[derive(Debug, Default)]
pub(super) struct RoomState {
    pub counterpart: Option<Counterpart>,
    /// Set for a room with many members (a group, an org) instead of a
    /// counterpart.
    pub members: Option<RoomMembers>,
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
        self.rooms.get(room)?.members.as_ref()
    }

    /// The one route a room takes: its frames, its Moss room, the node
    /// address its session shares and the path its header shows all follow
    /// it. A chat is direct only while its counterpart is trusted there and
    /// in every other chat with the same contact (ADR 0058).
    pub fn room_route(&self, room: &str, always_anonymous: bool) -> Route {
        let state = self.rooms.get(room);
        if let Some(members) = state.and_then(|state| state.members.as_ref()) {
            return self.members_route(members, always_anonymous);
        }
        let direct = state
            .and_then(|state| state.counterpart.as_ref())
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
        self.rooms
            .values()
            .filter_map(|state| state.counterpart.as_ref())
    }

    /// Whether nothing sent for `room`'s conversation, its wakes included,
    /// may show this installation's address.
    pub fn tor_only(&self, room: &str, always_anonymous: bool) -> bool {
        self.room_route(room, always_anonymous) == Route::Tor
    }

    /// The chats other than `room`: their route may change with `room`'s.
    pub fn other_chats(&self, room: &str) -> Vec<String> {
        self.rooms
            .iter()
            .filter(|(name, state)| name.as_str() != room && state.counterpart.is_some())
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
            .filter(|state| state.counterpart.is_some() || state.members.is_some())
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
            .counterpart
            .as_ref()?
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
mod tests {
    use super::*;

    fn counterpart(account: &str, trusted: bool) -> Counterpart {
        Counterpart {
            accounts: vec![AccountId::new(account)],
            onion: None,
            trusted,
            ..Default::default()
        }
    }

    #[test]
    fn only_a_trusted_counterpart_gets_the_direct_path_and_only_without_the_toggle() {
        let mut policy = Policy::default();
        policy.room_mut("trusted").counterpart = Some(counterpart("a", true));
        policy.room_mut("stranger").counterpart = Some(counterpart("b", false));
        policy.room_mut("undescribed");
        assert_eq!(policy.room_route("trusted", false), Route::Direct);
        assert_eq!(policy.room_route("trusted", true), Route::Tor);
        assert_eq!(policy.room_route("stranger", false), Route::Tor);
        assert_eq!(policy.room_route("undescribed", false), Route::Tor);
        assert_eq!(policy.room_route("unknown", false), Route::Tor);
    }

    #[test]
    fn an_account_takes_the_strictest_route_any_conversation_gives_it() {
        let mut policy = Policy::default();
        policy.room_mut("one").counterpart = Some(counterpart("a", true));
        policy.room_mut("two").counterpart = Some(counterpart("a", false));
        let a = AccountId::new("a");
        assert_eq!(policy.account_route(&a, false), Route::Tor);
        policy.remove_room("two");
        assert_eq!(policy.account_route(&a, false), Route::Direct);
        assert_eq!(policy.account_route(&a, true), Route::Tor);
        let own_device = AccountId::new("own");
        policy.own_devices.insert(own_device.clone());
        assert_eq!(policy.account_route(&own_device, true), Route::Direct);
    }

    // A chat trusted before it knows whom it is with cannot be judged
    // against that contact's other chats: it stays on Tor (MOSH-173).
    #[test]
    fn a_trusted_chat_that_names_no_account_yet_is_reached_over_tor() {
        let mut policy = Policy::default();
        policy.room_mut("unnamed").counterpart = Some(Counterpart {
            trusted: true,
            ..Default::default()
        });
        assert_eq!(policy.room_route("unnamed", false), Route::Tor);
    }

    // An account nothing vouches for is a stranger: a frame to it never
    // shows the node (MOSH-173 review).
    #[test]
    fn an_account_no_conversation_names_is_reached_only_over_tor() {
        let mut policy = Policy::default();
        let stranger = AccountId::new("stranger");
        assert_eq!(policy.account_route(&stranger, false), Route::Tor);
        policy.own_devices.insert(stranger.clone());
        assert_eq!(policy.account_route(&stranger, false), Route::Direct);
    }

    // A contact trusted in one chat and not in another is reached over Tor,
    // so the trusted chat's wakes must not show the address either.
    #[test]
    fn a_trusted_chat_is_tor_only_while_its_contact_s_route_is_tor() {
        let mut policy = Policy::default();
        policy.room_mut("trusted").counterpart = Some(counterpart("a", true));
        assert!(!policy.tor_only("trusted", false));
        assert!(policy.tor_only("trusted", true));
        policy.room_mut("other").counterpart = Some(counterpart("a", false));
        assert!(policy.tor_only("trusted", false));
        assert_eq!(policy.room_route("trusted", false), Route::Tor);
    }

    // A contact's linked device is the contact: a chat that does not trust
    // the contact's first device takes the direct path from its second too.
    #[test]
    fn a_linked_device_of_a_contact_untrusted_elsewhere_is_reached_over_tor() {
        let mut policy = Policy::default();
        let mut both = counterpart("a", true);
        both.accounts.push(AccountId::new("a2"));
        policy.room_mut("trusted").counterpart = Some(both);
        let second = AccountId::new("a2");
        assert_eq!(policy.account_route(&second, false), Route::Direct);

        policy.room_mut("other").counterpart = Some(counterpart("a", false));
        assert_eq!(policy.account_route(&second, false), Route::Tor);
        assert_eq!(policy.room_route("trusted", false), Route::Tor);
    }

    #[test]
    fn a_room_with_many_members_is_direct_only_while_every_one_is_trusted() {
        let member =
            |account: &str| super::super::super::RoomMember::new(AccountId::new(account), None);
        let mut policy = Policy::default();
        policy.room_mut("chat-a").counterpart = Some(counterpart("a", true));
        policy.room_mut("chat-b").counterpart = Some(counterpart("b", true));
        let mut members = RoomMembers {
            members: vec![member("a"), member("b")],
            complete: true,
            moss_room: None,
        };
        policy.room_mut("group").members = Some(members.clone());
        assert_eq!(policy.room_route("group", false), Route::Direct);
        assert_eq!(policy.room_route("group", true), Route::Tor);

        members.complete = false;
        policy.room_mut("group").members = Some(members.clone());
        assert_eq!(policy.room_route("group", false), Route::Tor);

        members.complete = true;
        members.members.push(member("stranger"));
        policy.room_mut("group").members = Some(members);
        assert_eq!(policy.room_route("group", false), Route::Tor);
    }
}
