//! A newly linked device trusts no contact until each sibling linked before
//! it has said it offered every chat it holds (ADR 0059). Otherwise a chat a
//! sibling keeps a contact out of could reach the device only after a chat
//! that trusts the same contact opened on Moss there.
//!
//! The device asks each such sibling every pump. The sibling answers with
//! the chats it is offering the device, and only once no chat it cannot
//! offer yet holds a contact back. The device counts the sibling when it
//! holds every chat named, so a lost offer keeps it waiting, and stores
//! that. A sibling that stays offline or never answers, as an older build
//! does, keeps the device on Tor: it costs latency, never a chat.

use super::super::*;
use super::invalid;
use super::runtime::send_packet;
use super::types::{DeviceMessage, Result};
use crate::device_link::identity::DeviceIdentity;
use crate::device_link::types::DeviceDescriptor;
use std::collections::BTreeSet;

/// The siblings listed in the roster before `own` that are not in
/// `offered`. Devices linked later are newer than this one and never
/// awaited; a revoked sibling has left the roster and is not either.
pub(super) fn awaited(
    roster: &[DeviceDescriptor],
    own: &DeviceDescriptor,
    offered: &BTreeSet<String>,
) -> Vec<DeviceDescriptor> {
    (roster.iter())
        .take_while(|device| *device != own)
        .filter(|device| !offered.contains(&device.device_id))
        .cloned()
        .collect()
}

impl PrivateDmSession {
    /// The chat has `device` in it already.
    fn held_by(&self, device: &DeviceDescriptor) -> bool {
        (self.membership.iter())
            .flat_map(|membership| &membership.topology.clients)
            .any(|client| client.device_id == device.device_id)
    }

    /// The chat is untrusted and names its contact, so it keeps that
    /// contact off Moss in every other chat.
    fn holds_contact_back(&self) -> bool {
        let counterpart = self.counterpart();
        !counterpart.trusted && !counterpart.accounts.is_empty()
    }

    /// Whether this pump hands the chat to `device`.
    fn hands_to(&self, identity: &DeviceIdentity, device: &DeviceDescriptor) -> bool {
        let to = device.account();
        self.device_signer.is_some()
            && (self.device_packets(identity).iter()).any(|(peer, message)| {
                *peer == to
                    && matches!(
                        message,
                        DeviceMessage::Offer(_) | DeviceMessage::Admission(_)
                    )
            })
    }
}

impl PrivateDmRuntime {
    /// Holds every contact back while a sibling linked before this device
    /// has not said it offered every chat, and answers those siblings. A
    /// roster or row that does not read holds them back too.
    pub(super) fn hold_contacts_until_offered(
        &self,
        identity: &DeviceIdentity,
    ) -> Vec<DeviceDescriptor> {
        let siblings = self.awaited_siblings(identity);
        self.transport
            .hold_back_contacts(siblings.as_ref().is_none_or(|s| !s.is_empty()));
        siblings.unwrap_or_default()
    }

    fn awaited_siblings(&self, identity: &DeviceIdentity) -> Option<Vec<DeviceDescriptor>> {
        let offered = self.sessions.persistence()?.siblings_offered().ok()?;
        let roster = identity.roster().devices().ok()?;
        Some(awaited(&roster, identity.device(), &offered))
    }

    /// The chats this device is offering `device` now, or None while a
    /// chat it cannot offer yet holds a contact back.
    fn offers_for(
        &self,
        identity: &DeviceIdentity,
        device: &DeviceDescriptor,
    ) -> Option<Vec<String>> {
        let mut offered = Vec::new();
        for session in self.sessions.values() {
            if session.hands_to(identity, device) {
                offered.push(session.session_id.clone());
            } else if !session.held_by(device) && session.holds_contact_back() {
                return None;
            }
        }
        Some(offered)
    }

    /// A sibling linked after this device asks which chats it is offered.
    pub(super) fn answer_offers_wanted(
        &self,
        identity: &DeviceIdentity,
        sender: &DeviceDescriptor,
    ) -> Result<()> {
        let Some(sessions) = self.offers_for(identity, sender) else {
            return Ok(());
        };
        let done = DeviceMessage::OffersDone { sessions };
        send_packet(&self.transport, identity, &sender.account(), done)
    }

    /// A sibling named the chats it offered: once this device holds each
    /// of them, the sibling no longer holds contacts back.
    pub(super) fn receive_offers_done(
        &self,
        identity: &DeviceIdentity,
        sender: &DeviceDescriptor,
        sessions: &[String],
    ) -> Result<()> {
        if !sessions.iter().all(|id| self.sessions.holds(id)) {
            return Ok(());
        }
        let store = self.sessions.persistence().ok_or_else(invalid)?;
        store.note_sibling_offered(&sender.device_id)?;
        self.hold_contacts_until_offered(identity);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn device(seed: u8) -> DeviceDescriptor {
        DeviceDescriptor::new(
            &SigningKey::from_bytes(&[seed; 32]),
            &format!("acct-{seed}"),
        )
    }

    // The laptop was linked third. The phone said it offered every chat;
    // the tablet, offline since, has not, so the laptop still waits.
    #[test]
    fn a_device_waits_for_every_sibling_linked_before_it() {
        let [phone, tablet, laptop, watch] = [1, 2, 3, 4].map(device);
        let roster = [phone.clone(), tablet.clone(), laptop.clone(), watch];
        let offered = BTreeSet::from([phone.device_id.clone()]);

        assert_eq!(awaited(&roster, &laptop, &offered), [tablet]);
        assert!(awaited(&roster, &phone, &BTreeSet::new()).is_empty());
    }
}
