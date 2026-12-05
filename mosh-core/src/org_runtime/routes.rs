//! Orgs follow the group rule (MOSH-178, ADR 0059): an org's room is on Moss
//! only while the user trusts every other member of its roster; otherwise
//! each frame goes to every member's onion over Tor.
//!
//! The roster names accounts, not onions, so each member claims its onion
//! in its signed Hello, and says whether it keeps the org off Moss. Hellos
//! sign themselves, so members pass on every one they hold. A joiner, who
//! has no roster yet, knocks at the door the bundle names; the member behind
//! it answers with the roster and the Hellos it holds, and keeps Tor up.

use super::*;
use crate::private_dm_runtime::{PublishError, RoomMember, RoomMembers};
use crate::room_routes::{Retell, RouteClaim};
use std::collections::BTreeMap;

/// Hellos kept are bounded, so strangers knocking cannot grow them.
const MAX_HEARD: usize = 1024;

/// What a Hello says beyond who sent it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct HelloRoute {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onion: Option<OnionAddress>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off_moss: bool,
    /// When the sender said so, by its clock: the newest Hello wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    /// The roster version the sender holds; a holder of a newer one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roster_version: Option<u64>,
}

impl HelloRoute {
    fn claim(&self) -> RouteClaim {
        RouteClaim {
            onion: self.onion,
            off_moss: self.off_moss,
            at_ms: self.at_ms.unwrap_or_default(),
        }
    }
}

struct Heard {
    route: HelloRoute,
    /// The signed frame as it came, to pass on verbatim.
    frame: Vec<u8>,
}

/// Every member's latest Hello, and when ours are due again.
#[derive(Default)]
pub(super) struct HeardHellos {
    by_account: BTreeMap<AccountId, Heard>,
    told: Retell<Telling>,
}

/// What our Hellos were last told with: whether we kept the org off Moss,
/// and the roster version we held.
#[derive(PartialEq)]
struct Telling {
    off_moss: bool,
    roster_version: Option<u64>,
}

impl OrgSession {
    /// The other members as the route policy needs them: the roster with
    /// the onions their Hellos claim, or, before this member is in it, the
    /// door alone.
    pub(super) fn room_members(&self) -> RoomMembers {
        let Some(roster) = self.roster.as_ref().filter(|_| self.in_roster()) else {
            return RoomMembers {
                members: self.door_member().into_iter().collect(),
                complete: false,
                moss_room: None,
            };
        };
        let members = roster
            .members
            .iter()
            .filter(|member| member.account_id != self.own_account)
            .map(|member| self.member(&member.account_id))
            .collect();
        RoomMembers {
            members,
            complete: true,
            moss_room: self.moss_room(),
        }
    }

    pub(super) fn member(&self, account: &AccountId) -> RoomMember {
        match self.heard.by_account.get(account) {
            Some(heard) => heard.route.claim().member(account.clone()),
            None => RoomMember::new(account.clone(), None),
        }
    }

    /// The member at the door, unless it is this one.
    fn door_member(&self) -> Option<RoomMember> {
        let door = self.door.as_ref().filter(|_| !self.at_door())?;
        Some(RoomMember::new(door.account.clone(), Some(door.onion)))
    }

    /// Whether this member answers at the door, and so keeps Tor up.
    fn at_door(&self) -> bool {
        self.door
            .as_ref()
            .is_some_and(|door| door.account == self.own_account)
    }

    pub(super) fn describe_members(&self) {
        self.rooms.note_members(&self.mesh_id, &self.room_members());
    }

    /// Opens the org's room behind the route policy, which puts it on Moss
    /// only while the members allow it.
    pub(super) fn open_room(&self) -> Result<(), OrgError> {
        self.describe_members();
        let channels = [self.control_channel.clone()];
        self.rooms
            .open_room(
                &self.mesh_id,
                &channels,
                self.listen_port,
                self.static_peer.clone(),
            )
            .map_err(OrgError::Moss)
    }

    pub(super) fn close_room(&self) {
        let channels = [self.control_channel.clone()];
        self.rooms
            .close_room(&self.mesh_id, &channels, &self.org_pubkey);
    }

    /// One frame for every member, the way the route policy reaches them.
    /// An empty room is no failure: org frames repeat on their own cadence.
    pub(super) fn publish(&self, bytes: &[u8]) -> Result<(), OrgError> {
        self.describe_members();
        match self
            .rooms
            .publish(&self.mesh_id, &self.control_channel, bytes)
        {
            Ok(()) | Err(PublishError::NoPeers(_)) => Ok(()),
            Err(PublishError::Other(error)) => Err(OrgError::Moss(error)),
        }
    }

    /// One frame for `to` alone, at its onion; in the room when it named none.
    pub(super) fn answer(&self, to: &AccountId, onion: Option<OnionAddress>, bytes: &[u8]) {
        let Some(onion) = onion else {
            let _ = self.publish(bytes);
            return;
        };
        let members = RoomMembers {
            members: vec![RoomMember::new(to.clone(), Some(onion))],
            complete: true,
            moss_room: None,
        };
        let _ = self
            .rooms
            .send_to_members(&self.mesh_id, &members, &self.control_channel, bytes);
    }

    /// What our Hello says now.
    pub(super) fn own_route(&self) -> HelloRoute {
        HelloRoute {
            onion: self.rooms.local_onion(),
            off_moss: self.in_roster() && self.rooms.tor_only(&self.mesh_id),
            at_ms: Some(crate::conversation::now_ms()),
            roster_version: self.roster.as_ref().map(|roster| roster.version),
        }
    }

    /// Keeps the newest Hello of each sender, and answers one sent to us:
    /// a sender behind on the roster gets it, and one heard for the first
    /// time gets every Hello held, so it learns where the members answer.
    pub(super) fn hear_hello(
        &mut self,
        sender: &AccountId,
        route: HelloRoute,
        frame: &[u8],
        relayed: bool,
    ) {
        if *sender == self.own_account {
            return;
        }
        let held = self.heard.by_account.get(sender);
        let first = held.is_none();
        let newer = held.is_none_or(|held| route.claim().supersedes(&held.route.claim()));
        if relayed && !newer {
            return;
        }
        if newer && (!first || self.heard.by_account.len() < MAX_HEARD) {
            let heard = Heard {
                route: route.clone(),
                frame: frame.to_vec(),
            };
            self.heard.by_account.insert(sender.clone(), heard);
        }
        if relayed {
            return;
        }
        let ours = self.roster.as_ref().map(|roster| roster.version);
        if ours.is_some() && route.roster_version < ours {
            self.send_roster(Some((sender, route.onion)));
        }
        if first {
            if let Some(hellos) = self.hellos_frame() {
                self.answer(sender, route.onion, &hellos);
            }
        }
    }

    /// Our Hello and every one held, in one frame.
    fn hellos_frame(&self) -> Option<Vec<u8>> {
        let own = signed_bytes(self, &self.hello())?;
        let hellos = std::iter::once(own)
            .chain(
                self.heard
                    .by_account
                    .values()
                    .map(|heard| heard.frame.clone()),
            )
            .map(|frame| encode(&frame))
            .collect();
        serde_json::to_vec(&OrgWire::Hellos { hellos }).ok()
    }

    pub(super) fn hello(&self) -> OrgMessage {
        OrgMessage::Hello {
            account: self.own_account.clone(),
            display_name: self.display_name.clone(),
            route: self.own_route(),
        }
    }

    /// Each turn: the door keeps Tor up for newcomers; a member not in the
    /// roster says hello; one in it tells every Hello it holds when its
    /// route or roster changes, and now and then for any that missed them.
    pub(super) fn turn(&mut self, now: u64) {
        self.describe_members();
        if self.at_door() {
            self.rooms.demand();
        }
        if !self.in_roster() {
            self.publish_hello();
            return;
        }
        if self.keep_room(now) {
            self.share_room();
        }
        let route = self.own_route();
        let telling = Telling {
            off_moss: route.off_moss,
            roster_version: route.roster_version,
        };
        if !self.heard.told.due(&telling, now) {
            return;
        }
        let sent = self.hellos_frame().map(|hellos| self.publish(&hellos));
        self.share_room();
        self.heard
            .told
            .told(telling, now, matches!(sent, Some(Ok(()))));
    }
}
