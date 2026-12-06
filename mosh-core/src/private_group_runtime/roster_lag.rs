//! The roster-lag buffer: commits from an author a newer roster promotes.

use super::*;

/// What a member on roster `own` does with a commit from a non-admin that
/// claims roster `claimed` (ADR 0005).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum LagClaim {
    /// A newer roster may promote the author: hold the commit until it lands.
    Buffer(u64),
    /// Further ahead than genuine lag ever is: drop it.
    BeyondHorizon(u64),
    /// No newer roster to wait for: drop it.
    NotNewer,
}

/// Reject absurd claims outright: an entry pinned at an unreachable version
/// (e.g. u64::MAX) would otherwise squat in the buffer forever. Genuine lag
/// is 1-2 versions deep. Checked: when even `own + HORIZON` overflows, no
/// claim can be within the horizon, so everything from a non-admin drops — a
/// plain `+` would panic in debug and wrap the horizon backwards in release,
/// admitting the very claims this exists to reject.
pub(super) fn lag_claim(own: Option<u64>, claimed: Option<u64>) -> LagClaim {
    if claimed <= own {
        return LagClaim::NotNewer;
    }
    let claimed = claimed.unwrap_or(0);
    let within_horizon = own
        .unwrap_or(0)
        .checked_add(ROSTER_LAG_HORIZON)
        .is_some_and(|horizon| claimed <= horizon);
    if within_horizon {
        LagClaim::Buffer(claimed)
    } else {
        LagClaim::BeyondHorizon(claimed)
    }
}

impl GroupSession {
    /// Hold a commit until the roster that promotes its author lands. The
    /// envelope signature proves only a key, and keys are free, so the slot
    /// goes to a key that already holds a leaf in this group: only a member
    /// can be the admin a newer roster promotes. Each member gets a few
    /// slots, and a full buffer makes the heaviest sender give one up.
    pub(super) fn buffer_roster_lagged(&mut self, entry: RosterLaggedCommit) {
        let sender = entry.sender_account.as_str();
        // Control frames skip the replay set; a redelivery is already held.
        if self
            .roster_lag
            .iter()
            .any(|held| held.sender_account == sender && held.commit_b64 == entry.commit_b64)
        {
            return;
        }
        let held = self
            .roster_lag
            .iter()
            .filter(|held| held.sender_account == sender)
            .count();
        if held >= ROSTER_LAG_PER_SENDER
            || !self
                .crypto
                .member_identities()
                .iter()
                .any(|id| id == sender)
        {
            dlog::write(
                LogLevel::Warn,
                kinds::COMMIT,
                &self.group_id,
                &format!("lagged commit from {sender} not buffered"),
            );
            return;
        }
        if self.roster_lag.len() >= ROSTER_LAG_CAP {
            self.evict_heaviest_lagged();
        }
        self.roster_lag.push(entry);
    }

    /// At cap, the sender holding the most slots gives up its oldest entry.
    /// A flood thus costs its own senders, never a member with fewer claims
    /// held, and a later genuine entry still finds room.
    fn evict_heaviest_lagged(&mut self) {
        let held = |sender: &AccountId| {
            self.roster_lag
                .iter()
                .filter(|entry| entry.sender_account == *sender)
                .count()
        };
        let heaviest = self
            .roster_lag
            .iter()
            .enumerate()
            .max_by_key(|(index, entry)| (held(&entry.sender_account), std::cmp::Reverse(*index)))
            .map(|(index, _)| index);
        if let Some(index) = heaviest {
            self.roster_lag.remove(index);
        }
    }

    /// Re-run lag-buffered commits after a roster change. Entries whose
    /// author became admin apply; entries still ahead of our roster stay;
    /// entries whose claimed version we now have (author still not admin)
    /// drop for good.
    pub(super) fn retry_roster_lagged(&mut self) {
        if self.roster_lag.is_empty() {
            return;
        }
        let mine = self.own_roster_version();
        let pending = std::mem::take(&mut self.roster_lag);
        for entry in pending {
            if self.roster_role_is_admin(&entry.sender_account) {
                if let Err(error) = self.apply_commit_sequenced(entry.commit_b64) {
                    dlog::write(
                        LogLevel::Warn,
                        kinds::COMMIT,
                        &self.group_id,
                        &format!("lagged commit apply failed: {error}"),
                    );
                }
            } else if Some(entry.roster_version) > mine {
                self.roster_lag.push(entry);
            }
        }
    }
}

#[cfg(test)]
#[path = "roster_lag_tests.rs"]
mod tests;
