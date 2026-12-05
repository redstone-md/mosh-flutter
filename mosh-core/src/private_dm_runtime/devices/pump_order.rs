//! The order a device pump sends its chats' packets in, so a newly linked
//! device knows every chat that holds a contact back before it opens any
//! other chat with that contact on Moss (ADR 0059).
//!
//! Packets to one device travel in order, and the device describes an
//! offered chat to its route policy as soon as the offer arrives. So offers
//! go first, and an admission to an own device waits while an untrusted
//! chat with the same contact cannot be offered to that device yet.

use super::super::*;
use super::types::{DeviceMembership, DeviceMessage};

/// One chat's packets of this pump, with what the order depends on.
pub(super) struct ChatPackets {
    counterparts: Vec<AccountId>,
    trusted: bool,
    /// Our own devices that already hold the chat.
    holders: Vec<AccountId>,
    packets: Vec<(AccountId, DeviceMessage)>,
}

impl ChatPackets {
    pub(super) fn new(
        session: &PrivateDmSession,
        packets: Vec<(AccountId, DeviceMessage)>,
    ) -> Self {
        let membership = session.membership.as_ref();
        Self {
            counterparts: session.counterpart().accounts,
            trusted: session.route.trusted,
            holders: membership.map_or_else(Vec::new, DeviceMembership::own_accounts),
            packets,
        }
    }

    fn offers_to(&self, device: &AccountId) -> bool {
        self.packets
            .iter()
            .any(|(to, message)| to == device && matches!(message, DeviceMessage::Offer(_)))
    }

    /// This untrusted chat holds its contact back from `device`, which
    /// does not know the chat and is not offered it now.
    fn holds_back_from(&self, device: &AccountId) -> bool {
        !self.trusted && !self.holders.contains(device) && !self.offers_to(device)
    }

    fn shares_contact(&self, other: &Self) -> bool {
        self.counterparts
            .iter()
            .any(|account| other.counterparts.contains(account))
    }
}

/// Every packet of the pump, offers first; an admission to one of
/// `own_devices` waits for a later pump while another chat holds its
/// contact back from that device.
pub(super) fn ordered(
    chats: &[ChatPackets],
    own_devices: &[AccountId],
) -> Vec<(AccountId, DeviceMessage)> {
    let held = |chat: &ChatPackets, to: &AccountId| {
        own_devices.contains(to)
            && chats.iter().any(|other| {
                !std::ptr::eq(other, chat)
                    && other.shares_contact(chat)
                    && other.holds_back_from(to)
            })
    };
    let mut offers = Vec::new();
    let mut rest = Vec::new();
    for chat in chats {
        for (to, message) in &chat.packets {
            match message {
                DeviceMessage::Offer(_) => offers.push((to.clone(), message.clone())),
                DeviceMessage::Admission(_) if held(chat, to) => {}
                _ => rest.push((to.clone(), message.clone())),
            }
        }
    }
    offers.extend(rest);
    offers
}
