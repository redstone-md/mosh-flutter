//! Which path each room and each account may take (MOSH-175).
//!
//! The rule is all or nothing: a counterpart gets the direct path only when
//! the user trusts it and has not asked to be anonymous with everyone.
//! Everything else goes through Tor or waits. A room nobody has described
//! yet is anonymous, so a frame that leaves before its session told the
//! policy who the counterpart is cannot leak.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::super::{ChatRoom, Counterpart, RoomMembers};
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

    pub fn room_route(&self, room: &str, always_anonymous: bool) -> Route {
        let state = self.rooms.get(room);
        if let Some(members) = state.and_then(|state| state.members.as_ref()) {
            return self.members_route(members, always_anonymous);
        }
        let trusted = state
            .and_then(|state| state.counterpart.as_ref())
            .is_some_and(|counterpart| counterpart.trusted);
        direct_if(trusted && !always_anonymous)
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
            && members.members.iter().all(|member| {
                if self.own_devices.contains(&member.account) {
                    return true;
                }
                let mut named = self.counterparts_naming(&member.account).peekable();
                named.peek().is_some() && named.all(|counterpart| counterpart.trusted)
            })
    }

    fn counterparts_naming<'a>(
        &'a self,
        account: &'a AccountId,
    ) -> impl Iterator<Item = &'a Counterpart> + 'a {
        self.rooms
            .values()
            .filter_map(|state| state.counterpart.as_ref())
            .filter(move |counterpart| counterpart.accounts.contains(account))
    }

    /// An own device always syncs directly. Any other account takes the
    /// route of the conversations that name it as a counterpart, and the
    /// strictest one wins; one no conversation names is a stranger and goes
    /// over Tor. Rooms with many members never count here, so a contact
    /// sharing an anonymous group keeps its own route.
    pub fn account_route(&self, account: &AccountId, always_anonymous: bool) -> Route {
        if self.own_devices.contains(account) {
            return Route::Direct;
        }
        let mut named = self.counterparts_naming(account).peekable();
        let trusted = named.peek().is_some() && named.all(|counterpart| counterpart.trusted);
        direct_if(trusted && !always_anonymous)
    }

    /// Whether nothing sent for `room`'s conversation, its wakes included,
    /// may show this installation's address: the room's route is Tor, or
    /// its counterpart's account route is.
    pub fn tor_only(&self, room: &str, always_anonymous: bool) -> bool {
        self.room_route(room, always_anonymous) == Route::Tor
            || self
                .counterpart_account(room)
                .is_some_and(|account| self.account_route(&account, always_anonymous) == Route::Tor)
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
