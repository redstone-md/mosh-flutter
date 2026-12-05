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
//!
//! Trust is each member's own, so a claim also says whether its member keeps
//! the room off Moss, and when it said so: the newest claim per leaf wins,
//! whoever passes it on. A member that trusts everyone then reaches one that
//! hides over Tor even while the room on Moss is busy.

use super::*;
use crate::onion_address::OnionAddress;
use crate::private_dm_runtime::{RoomMember, RoomMembers};
use crate::room_routes::{Retell, RouteClaim};
use crate::sender_auth::SenderProof;
use std::collections::BTreeMap;

const DOMAIN: &str = "mosh-group-member-route-v1";
/// A claim that also says whether its member keeps the room off Moss.
const DOMAIN_V2: &str = "mosh-group-member-route-v2";
/// Claims kept for leaves not in the tree yet (joiners waiting for a
/// Welcome) are bounded, so strangers cannot grow the record.
const MAX_ROUTES: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MemberRoute {
    account: AccountId,
    onion: OnionAddress,
    proof: SenderProof,
    /// A v1 claim says nothing here: its member is taken to be on Moss.
    #[serde(default)]
    off_moss: bool,
    /// When the member signed the claim, by its own clock; 0 for v1.
    #[serde(default)]
    at_ms: u64,
}

impl MemberRoute {
    fn claim(&self) -> RouteClaim {
        RouteClaim {
            onion: Some(self.onion),
            off_moss: self.off_moss,
            at_ms: self.at_ms,
        }
    }

    fn member(&self) -> RoomMember {
        self.claim().member(self.account.clone())
    }
}

/// What the claims were last told with: the epoch, and whether this member
/// was off Moss then.
#[derive(Debug, Clone, PartialEq)]
struct Telling {
    epoch: Option<u64>,
    off_moss: bool,
}

/// Each member's latest claim, by its MLS leaf key (hex).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct MemberRoutes {
    by_signer: BTreeMap<String, MemberRoute>,
    #[serde(skip)]
    told: Retell<Telling>,
    /// The next telling goes to each member on its own rather than to the
    /// room: members that drew a new room secret may sit in different rooms.
    #[serde(skip)]
    to_each: bool,
}

impl MemberRoutes {
    pub(super) fn is_empty(&self) -> bool {
        self.by_signer.is_empty()
    }

    fn proofs(&self) -> impl Iterator<Item = &SenderProof> {
        self.by_signer.values().map(|route| &route.proof)
    }

    /// Offers the claims again on the next turn, to each member on its own.
    pub(super) fn retell_to_each(&mut self) {
        self.told.now();
        self.to_each = true;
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

    /// Whether this member keeps the room off Moss: its route does not
    /// allow Moss, or it knows no name for the room there.
    pub(super) fn off_moss(&self) -> bool {
        self.moss_room().is_none() || self.rooms.tor_only(&self.mesh_id)
    }

    /// This member's own claim. None on a transport without Tor. A joiner
    /// cannot judge the group before its Welcome, so its claim says nothing
    /// of Moss until the first one it tells as a member.
    pub(super) fn own_route(&self) -> Option<SenderProof> {
        let onion = self.rooms.local_onion()?;
        let off_moss = self.joined && self.off_moss();
        let at_ms = crate::conversation::now_ms();
        let payload = serde_json::to_vec(&(DOMAIN_V2, onion, off_moss, at_ms)).ok()?;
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
            let stale = self
                .routes
                .by_signer
                .get(&signer)
                .is_some_and(|held| !route.claim().supersedes(&held.claim()));
            if signer == own || full || stale {
                continue;
            }
            self.routes.by_signer.insert(signer, route);
            self.record_dirty = true;
        }
    }

    fn verify_route(&self, proof: &SenderProof) -> Option<(String, MemberRoute)> {
        let sender = proof.verify(&self.route_context()).ok()?;
        let claim = read_claim(&sender.payload)?;
        let route = MemberRoute {
            account: sender.account,
            onion: claim.onion?,
            proof: proof.clone(),
            off_moss: claim.off_moss,
            at_ms: claim.at_ms,
        };
        Some((hex::encode(sender.mls_signer), route))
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
            moss_room: self.moss_room(),
        };
        for signer in crypto.member_signers() {
            match self.routes.by_signer.get(&signer) {
                _ if signer == own => {}
                Some(route) => members.members.push(route.member()),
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

    /// The member whose claim names `account`.
    pub(super) fn member_with_account(&self, account: &AccountId) -> Option<RoomMember> {
        self.routes
            .by_signer
            .values()
            .find(|route| route.account == *account)
            .map(MemberRoute::member)
    }

    /// The member at MLS leaf `signer` (hex), as far as its claim says.
    pub(super) fn member_at(&self, signer: &str) -> Option<RoomMember> {
        self.routes.by_signer.get(signer).map(MemberRoute::member)
    }

    /// Tells the members every claim held, once per epoch, at once when
    /// this member moves on or off Moss, and again now and then for any that
    /// missed it, sooner while nobody took them.
    pub(super) fn tell_routes(&mut self, now: u64) {
        if !self.joined || !self.crypto.is_ready() {
            return;
        }
        let telling = Telling {
            epoch: self.crypto.epoch(),
            off_moss: self.off_moss(),
        };
        if !self.routes.told.due(&telling, now) {
            return;
        }
        let routes = self.known_routes();
        if routes.is_empty() {
            return;
        }
        let envelope = ControlEnvelope::MemberRoutes {
            group_id: self.group_id.clone(),
            routes,
            room: self.share_room(),
        };
        let Ok(payload) = self.control_bytes(&envelope) else {
            return;
        };
        let sent = match self.routes.to_each {
            true => self.rooms.send_to_members(
                &self.mesh_id,
                &self.room_members(),
                &self.control_channel,
                &payload,
            ),
            false => self.publish_room(&self.control_channel, &payload),
        };
        self.routes.to_each &= sent.is_err();
        self.routes.told.told(telling, now, sent.is_ok());
    }
}

/// The claim a member signed; a v1 claim says only where it answers.
fn read_claim(payload: &[u8]) -> Option<RouteClaim> {
    if let Ok((domain, onion, off_moss, at_ms)) =
        serde_json::from_slice::<(String, OnionAddress, bool, u64)>(payload)
    {
        let claim = RouteClaim {
            onion: Some(onion),
            off_moss,
            at_ms,
        };
        return (domain == DOMAIN_V2).then_some(claim);
    }
    let (domain, onion): (String, OnionAddress) = serde_json::from_slice(payload).ok()?;
    let claim = RouteClaim {
        onion: Some(onion),
        off_moss: false,
        at_ms: 0,
    };
    (domain == DOMAIN).then_some(claim)
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
