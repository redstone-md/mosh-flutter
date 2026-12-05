//! What a member of a room with many members (a group, an org) claims about
//! its route, and when the claims it holds are told again (ADR 0059).
//! Groups and orgs carry the claims in frames of their own; both keep the
//! newest claim per member and retell them on one schedule.

use crate::account_id::AccountId;
use crate::onion_address::OnionAddress;
use crate::private_dm_runtime::RoomMember;

/// A member that missed the claims once hears them again this often.
const RETELL_EVERY_MS: u64 = 60_000;
/// Claims nobody took are offered again this soon.
const RETRY_AFTER_MS: u64 = 5_000;

/// Where a member answers over Tor and whether it keeps the room off Moss,
/// as it said at `at_ms` by its own clock (0 when it did not say when).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RouteClaim {
    pub onion: Option<OnionAddress>,
    pub off_moss: bool,
    pub at_ms: u64,
}

impl RouteClaim {
    /// Whether this claim replaces `held`, the one kept for the same
    /// member: the newest wins, whoever passes it on.
    pub fn supersedes(&self, held: &Self) -> bool {
        self.at_ms > held.at_ms || (self.at_ms == held.at_ms && self != held)
    }

    /// `account` as the route policy sees it with this claim.
    pub fn member(&self, account: AccountId) -> RoomMember {
        RoomMember {
            off_moss: self.off_moss,
            ..RoomMember::new(account, self.onion)
        }
    }
}

/// When a member tells the claims it holds again: at once when what it
/// tells with them changes (`S`), else now and then for any member that
/// missed them, sooner while nobody took them.
#[derive(Debug, Clone)]
pub(crate) struct Retell<S> {
    told: Option<Told<S>>,
}

#[derive(Debug, Clone)]
struct Told<S> {
    with: S,
    next_ms: u64,
}

impl<S> Default for Retell<S> {
    fn default() -> Self {
        Self { told: None }
    }
}

impl<S: PartialEq> Retell<S> {
    pub fn due(&self, with: &S, now_ms: u64) -> bool {
        self.told
            .as_ref()
            .is_none_or(|told| told.with != *with || now_ms >= told.next_ms)
    }

    /// The claims went out with `with`; `taken` says whether anyone took
    /// them.
    pub fn told(&mut self, with: S, now_ms: u64, taken: bool) {
        let wait = if taken {
            RETELL_EVERY_MS
        } else {
            RETRY_AFTER_MS
        };
        self.told = Some(Told {
            with,
            next_ms: now_ms + wait,
        });
    }

    /// Tells them again on the next turn.
    pub fn now(&mut self) {
        self.told = None;
    }
}
