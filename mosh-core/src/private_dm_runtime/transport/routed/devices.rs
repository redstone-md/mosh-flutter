//! Linked devices on the routed transport (MOSH-178): the account's own
//! devices count as trusted members everywhere, and every device in a chat
//! is reached over Tor at its own onion.
use super::super::{Counterpart, NodeAddressing, RoomMember};
use super::RoutedDmTransport;
use crate::account_id::AccountId;

impl RoutedDmTransport {
    /// Every room follows the new roster at once. A device that left it
    /// may have heard the node in a room it shared with us, so the node
    /// moves, after every room left Moss where it must.
    pub(super) fn follow_own_devices(&self, devices: &[AccountId]) {
        let changed = self
            .policy()
            .set_own_devices(devices.iter().cloned().collect());
        match changed {
            Some(true) => self.rotate_address(),
            Some(false) => {
                let rooms = self.policy().room_ids();
                for room in rooms {
                    self.reconcile(&room);
                }
            }
            None => {}
        }
    }

    /// While a newly linked device has not heard of every chat its
    /// siblings hold, it trusts no contact (ADR 0059).
    pub(super) fn follow_held_contacts(&self, held: bool) {
        if !self.policy().hold_contacts(held) {
            return;
        }
        let rooms = self.policy().room_ids();
        self.follow_trust(&rooms);
    }

    /// Tor learns each device's onion on its own, so a frame of the room
    /// reaches every device that named one.
    pub(super) fn learn_device_onions(&self, room: &str, devices: &[RoomMember]) {
        for device in devices {
            let Some(onion) = device.onion else {
                continue;
            };
            let counterpart = Counterpart {
                accounts: vec![device.account.clone()],
                onion: Some(onion),
                trusted: false,
                ..Default::default()
            };
            self.tor.note_counterpart(room, &counterpart);
        }
    }
}
