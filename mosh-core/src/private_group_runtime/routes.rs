//! Who the other members are and where their onion services answer, so the
//! route policy can judge the group and Tor can reach each member
//! (MOSH-178, ADR 0059).
//!
//! A plain group's MLS leaves carry display names, not accounts. Each member
//! therefore signs a claim with both its account key and its MLS leaf key
//! ([`SenderProof`]): this account, at this leaf, answers at this onion. A
//! claim is self-standing, so any member may pass it on: the joiner sends
//! its own with the KeyPackage, the admin hands every claim it holds to the
//! joiner in the Welcome, and each member tells the others all it holds
//! once per epoch. Only a claim whose leaf is in the tree names a member; a
//! leaf without one is a member nobody can judge, so the group stays
//! anonymous until it is known.

use super::*;
use crate::onion_address::OnionAddress;
use crate::private_dm_runtime::{RoomMember, RoomMembers};
use crate::sender_auth::SenderProof;
use std::collections::BTreeMap;

const DOMAIN: &str = "mosh-group-member-route-v1";
/// Claims kept for leaves not in the tree yet (joiners waiting for a
/// Welcome) are bounded, so strangers cannot grow the record.
const MAX_ROUTES: usize = 256;
/// A member that missed the claims once hears them again this often.
const RETELL_EVERY_MS: u64 = 60_000;
/// Claims nobody took are offered again this soon.
const RETRY_AFTER_MS: u64 = 5_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MemberRoute {
    account: AccountId,
    onion: OnionAddress,
    proof: SenderProof,
}

/// Each member's latest claim, by its MLS leaf key (hex).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct MemberRoutes {
    by_signer: BTreeMap<String, MemberRoute>,
    /// The epoch the claims were last offered in, and when they are due again.
    #[serde(skip)]
    told: Option<(Option<u64>, u64)>,
}

impl MemberRoutes {
    pub(super) fn is_empty(&self) -> bool {
        self.by_signer.is_empty()
    }

    fn proofs(&self) -> impl Iterator<Item = &SenderProof> {
        self.by_signer.values().map(|route| &route.proof)
    }
}

impl GroupSession {
    fn route_context(&self) -> OrgContext<'_> {
        OrgContext {
            org_pubkey: self.org_pubkey.as_deref().unwrap_or(""),
            mesh_id: &self.mesh_id,
            channel_kind: &self.control_channel,
        }
    }

    /// This member's own claim. None on a transport without Tor.
    pub(super) fn own_route(&self) -> Option<SenderProof> {
        let onion = self.rooms.local_onion()?;
        let payload = serde_json::to_vec(&(DOMAIN, onion)).ok()?;
        SenderProof::sign(
            self.node.account_signer(),
            &self.crypto,
            &self.route_context(),
            payload,
        )
        .ok()
    }

    /// Own claim first, then every claim held: what a joiner or a member
    /// that missed some is told.
    pub(super) fn known_routes(&self) -> Vec<SenderProof> {
        self.own_route()
            .into_iter()
            .chain(self.routes.proofs().cloned())
            .collect()
    }

    /// Keeps each claim that verifies, newest per leaf. Own leaf is skipped.
    pub(super) fn accept_routes(&mut self, proofs: &[SenderProof]) {
        let own = hex::encode(self.crypto.signer_public());
        for proof in proofs {
            let Some((signer, route)) = self.verify_route(proof) else {
                continue;
            };
            let full = self.routes.by_signer.len() >= MAX_ROUTES
                && !self.routes.by_signer.contains_key(&signer);
            let same = self
                .routes
                .by_signer
                .get(&signer)
                .is_some_and(|held| held.account == route.account && held.onion == route.onion);
            if signer == own || full || same {
                continue;
            }
            self.routes.by_signer.insert(signer, route);
            self.record_dirty = true;
        }
    }

    fn verify_route(&self, proof: &SenderProof) -> Option<(String, MemberRoute)> {
        let sender = proof.verify(&self.route_context()).ok()?;
        let (domain, onion): (String, OnionAddress) =
            serde_json::from_slice(&sender.payload).ok()?;
        (domain == DOMAIN).then(|| {
            let route = MemberRoute {
                account: sender.account,
                onion,
                proof: proof.clone(),
            };
            (hex::encode(sender.mls_signer), route)
        })
    }

    /// The other members as the route policy needs them. Before the
    /// Welcome, the inviter the invitation names is all there is.
    pub(super) fn room_members(&self) -> RoomMembers {
        if !self.crypto.is_ready() {
            return self.inviter_members();
        }
        self.members_at(&self.crypto)
    }

    /// The other members of the tree `crypto` holds, and the room's name on
    /// Moss if this member was given one.
    pub(super) fn members_at(&self, crypto: &MlsSessionCrypto) -> RoomMembers {
        let own = hex::encode(crypto.signer_public());
        let mut members = RoomMembers {
            members: Vec::new(),
            complete: true,
            moss_room: self.room_secret.as_ref().map(|secret| secret.moss_room()),
        };
        for signer in crypto.member_signers() {
            match self.routes.by_signer.get(&signer) {
                _ if signer == own => {}
                Some(route) => members.members.push(RoomMember {
                    account: route.account.clone(),
                    onion: Some(route.onion),
                }),
                None => members.complete = false,
            }
        }
        members
    }

    /// Before the Welcome the group is never judged trusted: the inviter's
    /// signature vouches for the inviter, not for the members the joiner
    /// cannot see yet. The inviter stays listed so Tor can dial it.
    fn inviter_members(&self) -> RoomMembers {
        RoomMembers {
            complete: false,
            ..self.inviter()
        }
    }

    /// Whom the joiner's KeyPackage goes to: the inviter alone, trusted with
    /// a direct frame only when its account signed the invitation, so a
    /// forged one is reached over Tor (ADR 0059).
    pub(super) fn inviter(&self) -> RoomMembers {
        let invite = self
            .invite_uri
            .as_deref()
            .and_then(|uri| ParsedGroupInvite::parse(uri).ok());
        RoomMembers {
            complete: invite.as_ref().is_some_and(|invite| invite.inviter_signed),
            moss_room: None,
            members: invite
                .and_then(|invite| invite.inviter)
                .into_iter()
                .collect(),
        }
    }

    /// Tells the transport who the members are, so the room takes the
    /// route they allow. Before every outbound frame and every turn.
    pub(super) fn describe_members(&self) {
        self.rooms.note_members(&self.mesh_id, &self.room_members());
    }

    /// Keeps the room secret a Welcome sealed for this member's first epoch.
    pub(super) fn take_room(&mut self, sealed: Option<&str>) {
        let opened = sealed.and_then(|sealed| {
            super::room_secret::RoomSecret::open(sealed, &self.crypto, &self.group_id)
        });
        if opened.is_some() && self.joined {
            self.room_secret = opened;
            self.record_dirty = true;
        }
    }

    /// The member whose claim names `account`.
    pub(super) fn member_with_account(&self, account: &AccountId) -> Option<RoomMember> {
        self.routes
            .by_signer
            .values()
            .find(|route| route.account == *account)
            .map(|route| RoomMember {
                account: route.account.clone(),
                onion: Some(route.onion),
            })
    }

    /// The member at MLS leaf `signer` (hex), as far as its claim says.
    pub(super) fn member_at(&self, signer: &str) -> Option<RoomMember> {
        self.routes.by_signer.get(signer).map(|route| RoomMember {
            account: route.account.clone(),
            onion: Some(route.onion),
        })
    }

    /// Tells the members every claim held, once per epoch and again now and
    /// then for any that missed it, sooner while nobody took them.
    pub(super) fn tell_routes(&mut self, now: u64) {
        if !self.joined || !self.crypto.is_ready() {
            return;
        }
        let epoch = self.crypto.epoch();
        let due = self
            .routes
            .told
            .is_none_or(|(told_epoch, next)| told_epoch != epoch || now >= next);
        if !due {
            return;
        }
        let routes = self.known_routes();
        if routes.is_empty() {
            return;
        }
        let envelope = ControlEnvelope::MemberRoutes {
            group_id: self.group_id.clone(),
            routes,
        };
        let Ok(payload) = self.control_bytes(&envelope) else {
            return;
        };
        let wait = match self.publish_room(&self.control_channel, &payload) {
            Ok(()) => RETELL_EVERY_MS,
            Err(_) => RETRY_AFTER_MS,
        };
        self.routes.told = Some((epoch, now + wait));
    }
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
