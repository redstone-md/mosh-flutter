//! How a group hands its room secret on (ADR 0059; the secret itself is
//! [`crate::room_secret`]).
//!
//! The creator mints the secret. A member hands it on sealed with a key
//! exported from an MLS epoch, so only a member of that epoch can open it,
//! and only while the group is on Moss for that member, which means it
//! trusts everyone in it: an admin to a joiner in the Welcome, and every
//! member to the others with its route claims, so a member admitted while
//! the group was off Moss learns it once the group comes back. Once a leaf
//! leaves, the new secret is sealed for an epoch the leaver is not in.

use std::collections::BTreeSet;

use crate::mls_crypto::MlsSessionCrypto;
use crate::room_secret::RoomKind;
pub(super) use crate::room_secret::RoomSecret;

const SEAL_LABEL: &str = "mosh-group-room-seal-v1";

impl super::GroupSession {
    /// The room's name on Moss, while this member holds a secret no former
    /// member knows.
    pub(super) fn moss_room(&self) -> Option<String> {
        self.fresh_room_secret()
            .map(|secret| secret.moss_room(RoomKind::Group))
    }

    pub(super) fn fresh_room_secret(&self) -> Option<&RoomSecret> {
        self.room_secret.as_ref().filter(|held| !held.is_stale())
    }

    fn leaves(&self) -> BTreeSet<String> {
        leaves_of(&self.crypto)
    }

    /// Keeps the room secret a Welcome sealed for this member's first epoch.
    /// A commit that takes a leaf out after it retires it, even before this
    /// member first looks at the members.
    pub(super) fn take_room(&mut self, sealed: Option<&str>) {
        let opened = sealed
            .and_then(|sealed| open(sealed, &self.crypto, &self.group_id))
            .and_then(|secret| String::from_utf8(secret).ok())
            .map(|secret| RoomSecret::drawn(secret, 0));
        if opened.is_some() && self.joined {
            self.room_secret = opened;
            self.record_dirty = true;
        }
    }

    /// A commit took a leaf out at epoch `departed`: the secret held from
    /// before it is stale at once, before this member looks at the members
    /// again. Called for every merged commit, own or received, so a member
    /// added and removed between two looks counts too.
    pub(super) fn retire_room_secret(&mut self, departed: Option<u64>) {
        if let (Some(held), Some(epoch)) = (self.room_secret.as_mut(), departed) {
            self.record_dirty |= held.retire_before(epoch);
        }
    }

    /// The group record with the held secret retired, for the store write
    /// of a commit that takes a leaf out: the stale mark is durable with the
    /// commit, and a crash before the next record write cannot bring the
    /// secret back. None while no secret is held.
    pub(super) fn retired_record(&self) -> Option<Vec<u8>> {
        let mut record = self.to_persisted_record();
        record.room_secret.as_mut()?.retire_before(u64::MAX);
        serde_json::to_vec(&record).ok()
    }

    /// Notices a leaf that went, and draws a new secret once the group is
    /// on Moss for this member again. Each turn, before the members are
    /// described.
    pub(super) fn keep_room_secret(&mut self) {
        let on_moss = !self.rooms.tor_only(&self.mesh_id);
        let epoch = self.crypto.epoch();
        let current = self.leaves();
        let Some(held) = self.room_secret.as_mut() else {
            return;
        };
        // The leaves are written with the record's next change; a leaf that
        // went is one at once.
        self.record_dirty |= held.notice(current.clone());
        if let (true, true, Some(epoch)) = (held.is_stale(), on_moss, epoch) {
            *held = RoomSecret::mint(epoch, current);
            self.record_dirty = true;
            self.routes.retell_to_each();
        }
    }

    /// The secret sealed for `epoch`'s members, as a Welcome carries it.
    pub(super) fn seal_room_for(&self, epoch: &MlsSessionCrypto) -> Option<String> {
        seal(self.fresh_room_secret()?.bare(), epoch, &self.group_id)
    }

    /// The secret sealed for the current epoch, to go with the route claims
    /// while the group is on Moss for this member.
    pub(super) fn share_room(&self) -> Option<String> {
        if self.rooms.tor_only(&self.mesh_id) {
            return None;
        }
        seal(
            &self.fresh_room_secret()?.shared(),
            &self.crypto,
            &self.group_id,
        )
    }

    /// Takes a secret another member handed on, when it opens for this
    /// epoch, was drawn by then and stands over the one held. One claiming a
    /// later epoch would outrank every secret drawn after it and outlive
    /// every removal until then.
    pub(super) fn adopt_room(&mut self, sealed: Option<&str>) {
        let epoch = self.crypto.epoch();
        let Some(shared) = sealed
            .and_then(|sealed| open(sealed, &self.crypto, &self.group_id))
            .and_then(|plain| RoomSecret::from_shared(&plain, self.leaves()))
            .filter(|shared| epoch.is_some_and(|epoch| shared.since() <= epoch))
        else {
            return;
        };
        if self
            .room_secret
            .as_ref()
            .is_none_or(|held| shared.newer_than(held))
        {
            self.room_secret = Some(shared);
            self.record_dirty = true;
        }
    }
}

fn leaves_of(crypto: &MlsSessionCrypto) -> BTreeSet<String> {
    crypto.member_signers().into_iter().collect()
}

/// The epoch a commit from `before` to `after` took a leaf out at, if it
/// did.
pub(super) fn departure(before: &MlsSessionCrypto, after: &MlsSessionCrypto) -> Option<u64> {
    after
        .epoch()
        .filter(|_| crate::room_secret::one_left(&leaves_of(before), &leaves_of(after)))
}

fn seal(plain: &[u8], crypto: &MlsSessionCrypto, group_id: &str) -> Option<String> {
    crate::room_secret::seal(plain, crypto, SEAL_LABEL, group_id.as_bytes())
}

/// Opens bytes sealed for `crypto`'s epoch; None if they were not.
fn open(sealed: &str, crypto: &MlsSessionCrypto, group_id: &str) -> Option<Vec<u8>> {
    crate::room_secret::open(sealed, crypto, SEAL_LABEL, group_id.as_bytes())
}
