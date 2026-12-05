//! The joining device's side of an approval: the trusted device added it
//! to the roster, and it takes that roster and acknowledges it.

use super::*;
use crate::device_link::identity::LinkReceipt;
use crate::device_link::roster::invalid;
use crate::device_link::wire::{self, LinkMessage};

impl DeviceLinkRuntime {
    /// An approval from the trusted device that adds exactly this joining
    /// device to the roster it offered, which this device may still take.
    /// Answers the approved roster's digest.
    fn check_approval(&self, signer: &str, roster: &DeviceRoster) -> Result<String> {
        let e = self.exchange.as_ref().ok_or_else(invalid)?;
        let trusted = e.trusted.as_ref().ok_or_else(invalid)?;
        if signer != trusted.signing_public_key {
            return Err(invalid());
        }
        roster.verifies_addition(
            e.base.as_ref().ok_or_else(invalid)?,
            e.joining.as_ref().ok_or_else(invalid)?,
            &trusted.device_id,
        )?;
        let hash = roster.digest()?;
        let already_adopted =
            e.awaits_adopted_approval(&self.identity) && hash == self.identity.roster().digest()?;
        if self.identity.revoked()? && !roster.extends(self.identity.roster())? {
            return Err(invalid());
        }
        if !self.identity.can_join()? && !already_adopted {
            return Err(invalid());
        }
        Ok(hash)
    }

    pub(super) fn approved(
        &mut self,
        signer: String,
        roster: DeviceRoster,
        devices_room: Option<[u8; 32]>,
    ) -> Result<()> {
        let hash = self.check_approval(&signer, &roster)?;
        let e = self.exchange.as_ref().ok_or_else(invalid)?;
        let trusted = e.trusted.as_ref().ok_or_else(invalid)?;
        let ack = wire::seal(
            &e.qr,
            &self.identity.key(),
            LinkMessage::Ack {
                roster_hash: hash.clone(),
            },
        )?;
        let mut record = self.identity.record.clone();
        record.roster = roster;
        record.account_certificate = None;
        record.pending = None;
        record.devices_room = devices_room.or(record.devices_room);
        record.consume(&e.qr, now());
        record.receipt = Some(LinkReceipt {
            qr: e.qr.clone(),
            trusted: trusted.clone(),
            roster_hash: hash,
            packet: ack.clone(),
        });
        self.identity.update(record)?;
        let _ = self.transport.send(&trusted.account(), &ack);
        self.exchange = None;
        self.phase = DeviceLinkPhase::Linked;
        self.error = None;
        Ok(())
    }
}
