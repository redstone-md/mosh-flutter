//! What the route policy is told and what it decides (ADR 0058, ADR 0059),
//! and the node address it lets this installation show.

use super::RoutedDmTransport;
use crate::account_id::AccountId;
use crate::node_addresses::NodeAddress;
use crate::private_dm_runtime::transport::{
    Counterpart, NodeAddressing, PublishError, RoomMember, RoomMembers, RoutePolicy, SiblingHolds,
};
use std::collections::BTreeSet;

impl RoutePolicy for RoutedDmTransport {
    fn note_counterparts(&self, chats: &[(String, Counterpart)]) {
        self.describe_chats(chats);
    }

    fn note_members(&self, room: &str, members: &RoomMembers) {
        self.describe_members(room, members);
    }

    fn note_device_onions(&self, room: &str, devices: &[RoomMember]) {
        self.learn_device_onions(room, devices);
    }

    fn note_own_devices(&self, devices: &[AccountId]) {
        self.follow_own_devices(devices);
    }

    fn follow_siblings(&self, holds: SiblingHolds) {
        self.follow_sibling_holds(holds);
    }

    fn contacts_held_back(&self) -> BTreeSet<AccountId> {
        self.policy().held_back()
    }

    fn send_to_members(
        &self,
        room: &str,
        members: &RoomMembers,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        self.hand_to_members(room, members, channel, payload)
    }

    fn tor_only(&self, room: &str) -> bool {
        self.policy()
            .tor_only(room, self.settings.always_anonymous())
    }
}

impl NodeAddressing for RoutedDmTransport {
    /// "Always anonymous" tells no one where the node runs.
    fn local_address(&self) -> Option<NodeAddress> {
        if self.settings.always_anonymous() {
            return None;
        }
        self.direct.local_address()
    }

    fn learn_address(&self, account: &AccountId, address: NodeAddress) -> bool {
        self.direct.learn_address(account, address)
    }

    /// Every room first follows its route, so a room the route no longer
    /// allows on Moss is left before the new node announces itself there.
    /// Calls then wait at rendezvous on the new node.
    fn rotate_address(&self) {
        let rooms = self.policy().room_ids();
        for room in rooms {
            self.reconcile(&room);
        }
        self.direct.rotate_address();
        self.calls.node_moved();
    }
}
