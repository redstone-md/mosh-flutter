//! The signed roster: sent to a member that asks, and taken from one that sends a newer one.

use super::*;

impl OrgSession {
    /// Our verified roster bytes verbatim (self-authenticating, travels bare
    /// — ADR 0007), to the whole org, or to one member that is behind.
    pub(super) fn send_roster(&mut self, to: Option<(&AccountId, Option<OnionAddress>)>) {
        #[cfg(test)]
        {
            self.roster_publishes += 1;
        }
        let Some(bytes) = self.roster_bytes.as_ref() else {
            return;
        };
        let wire = OrgWire::Roster {
            roster_b64: encode(bytes),
        };
        let Ok(payload) = serde_json::to_vec(&wire) else {
            return;
        };
        let sent = match to {
            Some((account, onion)) => {
                self.answer(account, onion, &payload);
                Ok(())
            }
            None => self.publish(&payload),
        };
        if let Err(error) = sent {
            dlog::write(
                LogLevel::Warn,
                kinds::PUBLISH,
                &self.org_pubkey,
                &format!("org roster publish failed: {error}"),
            );
        }
    }

    pub(super) fn absorb_roster_bytes(&mut self, persistence: Option<&Persistence>, bytes: &[u8]) {
        let stored_version = self.roster.as_ref().map(|r| r.version);
        match org_roster::verify(bytes, &self.org_pubkey, stored_version) {
            Ok(roster) => {
                if !self.note_removal(persistence, &roster) {
                    return;
                }
                // Revocation is NOT event-driven off this diff: the group
                // runtime reconciles its trees against the persisted roster
                // (survives restarts and absorbs from any drain path). A
                // roster the store refused is not taken either, so it is
                // taken, and stored, when it comes again instead of being
                // dropped as a duplicate.
                if let Some(p) = persistence {
                    if let Err(error) = p.put_org_roster(&self.org_pubkey, bytes) {
                        dlog::write(
                            LogLevel::Warn,
                            kinds::PERSIST,
                            &self.org_pubkey,
                            &format!("org roster persist failed, roster not taken: {error}"),
                        );
                        return;
                    }
                }
                self.roster = Some(roster);
                self.roster_bytes = Some(bytes.to_vec());
            }
            Err(RosterError::Rollback { stored, received }) if received < stored => {
                // The sender is behind — serve them our newer roster.
                // `received == stored` is a plain duplicate broadcast and is
                // dropped silently to avoid re-broadcast ping-pong.
                self.send_roster(None);
            }
            Err(RosterError::Rollback { .. }) => {}
            Err(error) => {
                dlog::write(
                    LogLevel::Warn,
                    kinds::VERIFY,
                    &self.org_pubkey,
                    &format!("org roster rejected: {error}"),
                );
            }
        }
    }
}

impl OrgSession {
    /// Notes an account that may have left by `roster`: one missing from
    /// the roster before, anyone in versions this member skipped, or
    /// anyone before the first roster it sees. Written before the roster
    /// that shows it, so a restart in between does not forget it
    /// (`room.rs`). False when the store refused it: the roster is not
    /// taken then, and noted again when it comes again.
    fn note_removal(&mut self, persistence: Option<&Persistence>, roster: &Roster) -> bool {
        let may_have_left = self.roster.as_ref().is_none_or(|before| {
            roster.version > before.version.saturating_add(1) || left(before, roster)
        });
        if !may_have_left {
            return true;
        }
        self.room.removal_at(roster.version);
        match self.save_room(persistence) {
            Ok(()) => true,
            Err(error) => {
                dlog::write(
                    LogLevel::Warn,
                    kinds::PERSIST,
                    &self.org_pubkey,
                    &format!("org removal persist failed, roster not taken: {error}"),
                );
                false
            }
        }
    }
}

/// Whether some member of `before` is no longer on `after`.
fn left(before: &Roster, after: &Roster) -> bool {
    before.members.iter().any(|member| {
        after
            .members
            .iter()
            .all(|now| now.account_id != member.account_id)
    })
}
