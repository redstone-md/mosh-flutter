//! An org's room on Moss is named after a secret only roster members hold
//! (ADR 0059, [`crate::room_secret`]), never after the bundle's mesh id: a
//! leaked bundle would otherwise lead to the room and every member's node.
//!
//! An admin draws the first secret; any other member draws one only after
//! waiting [`FIRST_SECRET_AFTER_MS`] in the roster without hearing one, so
//! a joiner does not move everyone to a room of its own. A member hands the
//! secret to every other roster member, each sealed to that member's
//! account key, and only while the org is on Moss for it. A member that
//! leaves the roster keeps its secret, so the members that stay draw a new
//! one under the new roster version.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::private_dm_runtime::RoomMembers;
use crate::room_secret::{RoomKind, RoomSecret};

const SEAL_INFO: &[u8] = b"mosh-org-room-seal-v1\0";
/// How long a member that is not an admin waits for someone else's secret.
pub(super) const FIRST_SECRET_AFTER_MS: u64 = 60_000;

/// Where this member stands with the org's room secret.
#[derive(Default)]
pub(super) struct OrgRoom {
    pub(super) secret: Option<RoomSecret>,
    /// When a member without a secret may draw the first one.
    first_after_ms: Option<u64>,
    /// The secret changed and the record has to be written
    /// ([`OrgSession::save_room`]).
    dirty: bool,
    /// The newest roster version at which an account may have left as far
    /// as this member knows: one it saw leave at, or the first roster it
    /// saw, since it knows nothing of who left before. A secret drawn
    /// before then may be known to that account, so it is taken only from
    /// a sender whose roster is as new. Stored with the secret, so a
    /// restart keeps it.
    pub(super) removed_at: u64,
}

impl OrgRoom {
    /// The room as stored. A record that kept no removal version counts
    /// one at the roster it holds, so a secret from before it is stale.
    pub(super) fn restored(
        secret: Option<RoomSecret>,
        removed_at: Option<u64>,
        roster: Option<&Roster>,
    ) -> Self {
        let mut room = Self {
            secret,
            removed_at: removed_at.unwrap_or_default(),
            ..Self::default()
        };
        if removed_at.is_none() {
            room.removal_at(roster.map_or(0, |roster| roster.version));
        }
        room
    }

    /// An account may have left the roster at `version`, so a secret held
    /// from before is stale. The record has to be written.
    pub(super) fn removal_at(&mut self, version: u64) {
        if version > self.removed_at {
            self.removed_at = version;
            self.dirty = true;
        }
        if let Some(secret) = self.secret.as_mut() {
            self.dirty |= secret.retire_before(version);
        }
    }
}

impl OrgSession {
    /// Writes the record when the room changed since the last write. A
    /// refused write keeps the change pending, so the next try writes it.
    pub(super) fn save_room(&mut self, persistence: Option<&Persistence>) -> Result<(), OrgError> {
        if !self.room.dirty {
            return Ok(());
        }
        let record = storage::persist_org_record(persistence, self.to_record())?;
        self.room.dirty = false;
        self.resolved_offer_ids.extend(record.resolved_offer_ids);
        self.prune_resolved_acceptances();
        Ok(())
    }

    /// The room's name on Moss, while this member holds a secret no former
    /// member knows.
    pub(super) fn moss_room(&self) -> Option<String> {
        self.room
            .secret
            .as_ref()
            .filter(|secret| !secret.is_stale())
            .map(|secret| secret.moss_room(RoomKind::Org))
    }

    fn roster_accounts(&self) -> BTreeSet<AccountId> {
        self.roster
            .iter()
            .flat_map(|roster| &roster.members)
            .map(|member| member.account_id.clone())
            .collect()
    }

    /// The roster's accounts as the room secret names its members.
    fn roster_signers(&self) -> BTreeSet<String> {
        self.roster_accounts()
            .into_iter()
            .map(AccountId::into_string)
            .collect()
    }

    fn is_admin(&self) -> bool {
        self.roster
            .iter()
            .flat_map(|roster| &roster.members)
            .any(|member| member.account_id == self.own_account && member.is_admin())
    }

    /// Each turn: notices a member that left, and draws a secret when none
    /// is held, or when the held one is stale and the org may be on Moss.
    /// Answers whether a new secret was drawn.
    pub(super) fn keep_room(&mut self, now: u64) -> bool {
        if !self.in_roster() {
            return false;
        }
        let Some(version) = self.roster.as_ref().map(|roster| roster.version) else {
            return false;
        };
        let current = self.roster_signers();
        let on_moss = !self.rooms.tor_only(&self.mesh_id);
        let admin = self.is_admin();
        let room = &mut self.room;
        let draw = match room.secret.as_mut() {
            Some(held) => {
                room.dirty |= held.notice(current.clone());
                held.is_stale() && on_moss
            }
            None => {
                let after = *room
                    .first_after_ms
                    .get_or_insert(now + FIRST_SECRET_AFTER_MS);
                admin || now >= after
            }
        };
        if draw {
            room.secret = Some(RoomSecret::mint(version, current));
            room.dirty = true;
        }
        draw
    }

    /// The secret for every other roster member, each sealed to its
    /// account key; None while the org is off Moss for this member, or
    /// while the secret was drawn under a roster newer than the one held,
    /// which may still list an account that left.
    pub(super) fn room_message(&self) -> Option<OrgMessage> {
        if self.rooms.tor_only(&self.mesh_id) {
            return None;
        }
        let roster = self.roster.as_ref().map_or(0, |roster| roster.version);
        let secret = self
            .room
            .secret
            .as_ref()
            .filter(|secret| !secret.is_stale() && secret.since() <= roster)?;
        let shared = secret.shared();
        let sealed = self
            .roster
            .iter()
            .flat_map(|roster| &roster.members)
            .filter(|member| member.account_id != self.own_account)
            .filter_map(|member| {
                let sealed =
                    crate::account_key::seal_to(member.account_id.as_str(), SEAL_INFO, &shared)
                        .ok()?;
                Some((member.account_id.clone(), encode(&sealed)))
            })
            .collect::<BTreeMap<_, _>>();
        (!sealed.is_empty()).then_some(OrgMessage::Room { sealed, roster })
    }

    /// Hands the secret to each other member on its own, at its node or
    /// its onion: before they share a secret they share no room.
    pub(super) fn share_room(&self) {
        let Some(bytes) = self
            .room_message()
            .and_then(|message| signed_bytes(self, &message))
        else {
            return;
        };
        let members = RoomMembers::each(
            self.roster_accounts()
                .into_iter()
                .filter(|account| *account != self.own_account)
                .map(|account| self.member(&account)),
        );
        let _ = self
            .rooms
            .send_to_members(&self.mesh_id, &members, &self.control_channel, &bytes);
    }

    /// Takes the secret a roster member sealed for us under its roster
    /// version `roster`, when it stands over the one held and was drawn
    /// after every removal this member may not have seen, or comes from a
    /// sender that saw them too. A secret from a roster newer than ours
    /// waits: we would hand it on to our roster, which may still list the
    /// account it was drawn to shut out. The sender hands it on again.
    pub(super) fn adopt_room(
        &mut self,
        sender: &AccountId,
        sealed: &BTreeMap<AccountId, String>,
        roster: u64,
    ) {
        if !self.sender_in_roster(sender) {
            return;
        }
        let removed_at = self.room.removed_at;
        let version = self.roster.as_ref().map_or(0, |roster| roster.version);
        let Some(shared) = sealed
            .get(&self.own_account)
            .and_then(|sealed| decode(sealed).ok())
            .and_then(|sealed| crate::account_key::open_with(&self.signer, SEAL_INFO, &sealed).ok())
            .and_then(|plain| RoomSecret::from_shared(&plain, self.roster_signers()))
            .filter(|shared| (removed_at..=version).contains(&shared.since().max(roster)))
        else {
            return;
        };
        if self
            .room
            .secret
            .as_ref()
            .is_none_or(|held| shared.newer_than(held))
        {
            self.room.secret = Some(shared);
            self.room.dirty = true;
        }
    }
}
