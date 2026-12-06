//! Each of the user's devices trusts a contact only while none of them
//! holds it back (ADR 0059). Otherwise a chat one device keeps a contact
//! out of, and has not handed to another yet, would let that other device
//! meet the contact on Moss in a chat that trusts it.
//!
//! Every device tells each sibling the contacts its own chats hold back,
//! and tells it again whenever that changes, until the sibling says it took
//! them. Each set carries a counter its sender raises with every change; a
//! device keeps only the highest a sibling sent, and a sibling counts a set
//! as taken only when the counter it hears back is its newest, so a set
//! arriving late never replaces a newer one. A device keeps what each
//! sibling told it, for its current link to the roster: revoked and linked
//! again, it asks anew. A newly linked
//! device trusts no contact until every device linked before it has told
//! it, and asks those every pump. A sibling that stays offline or never
//! answers, as an older build does, keeps the device on Tor: it costs
//! latency, never a chat.

use super::super::*;
use super::invalid;
use super::runtime::send_packet;
use super::types::{DeviceMessage, Result};
use crate::device_link::identity::DeviceIdentity;
use crate::device_link::types::DeviceDescriptor;
use crate::persistence::{HeldSet, SiblingAnswers};

/// What `answers`, kept for this device's link `link`, say the siblings in
/// `roster` hold back, and the siblings listed before `own` that have not
/// said yet. Devices linked later are newer than this one and never
/// awaited; a revoked sibling has left the roster and counts no more.
fn holds(
    roster: &[DeviceDescriptor],
    own: &DeviceDescriptor,
    link: usize,
    answers: SiblingAnswers,
) -> (SiblingHolds, Vec<DeviceDescriptor>) {
    let held = if answers.link == link {
        answers.held
    } else {
        Default::default()
    };
    let awaited: Vec<_> = (roster.iter())
        .take_while(|device| *device != own)
        .filter(|device| !held.contains_key(&device.device_id))
        .cloned()
        .collect();
    if !awaited.is_empty() {
        return (SiblingHolds::Unknown, awaited);
    }
    let known = (roster.iter())
        .filter_map(|device| held.get(&device.device_id))
        .flat_map(|set| set.accounts.iter().cloned())
        .collect();
    (SiblingHolds::Known(known), awaited)
}

/// The sibling `sender`, if it is one of this device's own in its roster.
fn sibling(identity: &DeviceIdentity, sender: &DeviceDescriptor) -> Result<()> {
    let devices = identity.roster().devices().map_err(|_| invalid())?;
    if sender == identity.device() || !devices.contains(sender) {
        return Err(invalid());
    }
    Ok(())
}

/// The roster entry that last linked this device, which keys what its
/// siblings answered; None when the roster cannot tell.
fn own_link(identity: &DeviceIdentity) -> Option<usize> {
    let roster = identity.roster();
    roster.link_of(&identity.device().device_id).ok().flatten()
}

impl PrivateDmRuntime {
    /// Holds back every contact a sibling holds back, and every contact
    /// while a sibling linked before this device has not said, and returns
    /// those it waits for. A roster or row that does not read holds every
    /// contact back.
    pub(super) fn follow_siblings(&self, identity: &DeviceIdentity) -> Vec<DeviceDescriptor> {
        let (holds, awaited) = self
            .sibling_holds(identity)
            .unwrap_or((SiblingHolds::Unknown, Vec::new()));
        self.transport.follow_siblings(holds);
        awaited
    }

    fn sibling_holds(
        &self,
        identity: &DeviceIdentity,
    ) -> Option<(SiblingHolds, Vec<DeviceDescriptor>)> {
        let answers = self.sessions.persistence()?.sibling_answers().ok()?;
        let own = identity.device();
        let link = own_link(identity)?;
        let roster = identity.roster().devices().ok()?;
        Some(holds(&roster, own, link, answers))
    }

    /// The contacts this device's chats hold back, numbered: the stored
    /// set while it still holds, else the new one under a higher counter,
    /// stored before any sibling hears it. None while the store refuses.
    fn own_held(&self) -> Option<HeldSet> {
        let store = self.sessions.persistence()?;
        let told = store.own_holds().ok()?;
        let accounts = self.transport.contacts_held_back();
        if told.accounts == accounts {
            return Some(told);
        }
        let counter = (told.counter + 1).max(now_ms());
        let held = HeldSet { counter, accounts };
        store.note_own_holds(&held).ok()?;
        Some(held)
    }

    /// What this device tells its siblings this pump: it asks those it
    /// waits for, and tells each one that has not taken them yet the
    /// contacts its chats hold back.
    pub(super) fn sibling_packets(
        &self,
        identity: &DeviceIdentity,
        told: &HashMap<AccountId, u64>,
    ) -> Vec<(AccountId, DeviceMessage)> {
        let awaited = self.follow_siblings(identity);
        let mut packets: Vec<_> = (awaited.iter())
            .map(|sibling| (sibling.account(), DeviceMessage::HeldContactsTaken(None)))
            .collect();
        let Some(held) = self.own_held() else {
            return packets;
        };
        let devices = identity.roster().devices().unwrap_or_default();
        for device in devices.iter().filter(|d| *d != identity.device()) {
            let account = device.account();
            if told.get(&account) != Some(&held.counter) {
                packets.push((account, DeviceMessage::HeldContacts(held.clone())));
            }
        }
        packets
    }

    /// A sibling told this device the contacts it holds back: they are
    /// held back here too from now on, unless a set it numbered higher
    /// arrived first, and the sibling hears the counter kept.
    pub(super) fn receive_held_contacts(
        &self,
        identity: &DeviceIdentity,
        sender: &DeviceDescriptor,
        held: HeldSet,
    ) -> Result<()> {
        sibling(identity, sender)?;
        let link = own_link(identity).ok_or_else(invalid)?;
        let store = self.sessions.persistence().ok_or_else(invalid)?;
        let kept = store.note_sibling_answer(link, &sender.device_id, held)?;
        self.follow_siblings(identity);
        let taken = DeviceMessage::HeldContactsTaken(Some(kept));
        send_packet(&self.transport, identity, &sender.account(), taken)
    }

    /// A sibling said which of this device's sets it keeps, or asked for
    /// them. Unless it keeps the newest, it is told again.
    pub(super) fn receive_held_contacts_taken(
        &mut self,
        identity: &DeviceIdentity,
        sender: &DeviceDescriptor,
        taken: Option<u64>,
    ) -> Result<()> {
        sibling(identity, sender)?;
        let held = self.own_held().ok_or_else(invalid)?;
        let account = sender.account();
        let told = &mut self.device_link.as_mut().ok_or_else(invalid)?.told;
        if taken == Some(held.counter) {
            told.insert(account, held.counter);
            return Ok(());
        }
        told.remove(&account);
        let message = DeviceMessage::HeldContacts(held);
        send_packet(&self.transport, identity, &account, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use std::collections::{BTreeMap, BTreeSet};

    fn device(seed: u8) -> DeviceDescriptor {
        DeviceDescriptor::new(
            &SigningKey::from_bytes(&[seed; 32]),
            &format!("acct-{seed}"),
        )
    }

    fn answers(link: usize, held: &[(&DeviceDescriptor, &str)]) -> SiblingAnswers {
        let mut answers = SiblingAnswers {
            link,
            held: BTreeMap::new(),
        };
        for (device, account) in held {
            let set = answers.held.entry(device.device_id.clone()).or_default();
            set.accounts.insert(AccountId::new(*account));
        }
        answers
    }

    // The laptop was linked third. The phone told it what it holds back;
    // the tablet, offline since, has not, so the laptop still waits.
    #[test]
    fn a_device_waits_for_every_sibling_linked_before_it() {
        let [phone, tablet, laptop, watch] = [1, 2, 3, 4].map(device);
        let roster = [phone.clone(), tablet.clone(), laptop.clone(), watch.clone()];

        let (holds, awaited) = holds(&roster, &laptop, 2, answers(2, &[(&phone, "bob")]));
        assert_eq!(
            (holds, awaited),
            (SiblingHolds::Unknown, vec![tablet.clone()])
        );

        let told = answers(2, &[(&phone, "bob"), (&tablet, "carol"), (&watch, "dave")]);
        let (holds, _) = super::holds(&roster, &laptop, 2, told);
        let held = ["bob", "carol", "dave"].map(AccountId::new);
        assert_eq!(holds, SiblingHolds::Known(BTreeSet::from(held)));
    }

    // What the laptop was told before it was revoked is not what its
    // siblings hold back now.
    #[test]
    fn answers_to_an_earlier_link_do_not_count() {
        let [phone, laptop] = [1, 2].map(device);
        let roster = [phone.clone(), laptop.clone()];

        let (holds, awaited) = holds(&roster, &laptop, 3, answers(1, &[(&phone, "bob")]));
        assert_eq!((holds, awaited), (SiblingHolds::Unknown, vec![phone]));
    }
}
