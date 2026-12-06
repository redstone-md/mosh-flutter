//! Roster member offers and the local DM links they establish.

use super::*;

impl OrgRuntime {
    /// Consume a pending offer; the returned view carries the invite URI
    /// for the DM runtime's accept path and the peer to link afterwards.
    pub fn accept_dm_offer(
        &mut self,
        org_pubkey: &str,
        offer_id: &str,
    ) -> Result<OrgDmOfferView, OrgError> {
        let offer = self.peek_dm_offer(org_pubkey, offer_id)?;
        let from = AccountId::new(offer.from_account_id.as_str());
        self.resolve_offer(org_pubkey, offer_id, Some((&from, None)))?;
        Ok(offer)
    }

    pub(crate) fn peek_dm_offer(
        &mut self,
        org_pubkey: &str,
        offer_id: &str,
    ) -> Result<OrgDmOfferView, OrgError> {
        self.drain_inbound();
        let session = self.session_mut(org_pubkey)?;
        let offer = session
            .dm_offers
            .iter()
            .find(|offer| offer.offer_id == offer_id)
            .cloned()
            .ok_or_else(|| OrgError::Codec(format!("unknown dm offer {offer_id}")))?;
        let from = AccountId::new(offer.from_account_id.as_str());
        if !session.in_roster() || !session.sender_in_roster(&from) {
            return Err(OrgError::Codec(
                "DM offer requires current roster members".into(),
            ));
        }
        crate::private_dm_runtime::invite_ownership::verify_offered_invite(
            &offer.invite_uri,
            from.as_str(),
            session.own_account.as_str(),
        )
        .map_err(OrgError::Codec)?;
        Ok(offer)
    }

    /// Consume a pending group offer; the view carries the invite URI for
    /// the group runtime's join path.
    pub fn accept_group_offer(
        &mut self,
        org_pubkey: &str,
        offer_id: &str,
    ) -> Result<OrgGroupOfferView, OrgError> {
        let offer = self.peek_group_offer(org_pubkey, offer_id)?;
        self.resolve_offer(org_pubkey, offer_id, None)?;
        Ok(offer)
    }

    pub(crate) fn peek_group_offer(
        &mut self,
        org_pubkey: &str,
        offer_id: &str,
    ) -> Result<OrgGroupOfferView, OrgError> {
        self.session_mut(org_pubkey)?
            .group_offers
            .iter()
            .find(|offer| offer.offer_id == offer_id)
            .cloned()
            .ok_or_else(|| OrgError::Codec(format!("unknown group offer {offer_id}")))
    }

    pub fn dismiss_group_offer(
        &mut self,
        org_pubkey: &str,
        offer_id: &str,
    ) -> Result<(), OrgError> {
        if !self
            .session_mut(org_pubkey)?
            .group_offers
            .iter()
            .any(|offer| offer.offer_id == offer_id)
        {
            return Ok(());
        }
        self.resolve_offer(org_pubkey, offer_id, None)
    }

    pub fn dismiss_dm_offer(&mut self, org_pubkey: &str, offer_id: &str) -> Result<(), OrgError> {
        if !self
            .session_mut(org_pubkey)?
            .dm_offers
            .iter()
            .any(|offer| offer.offer_id == offer_id)
        {
            return Ok(());
        }
        self.resolve_offer(org_pubkey, offer_id, None)
    }

    /// Offer a DM to a roster member: lib.rs creates the invite via the DM
    /// runtime first, then routes the URI here. The link is recorded
    /// immediately so the sender's UI can navigate before the session id is
    /// known; `link_dm` fills it in.
    pub fn send_dm_offer(
        &mut self,
        org_pubkey: &str,
        target: &AccountId,
        invite_uri: &str,
    ) -> Result<(), OrgError> {
        let session = self.session_mut(org_pubkey)?;
        if !session.in_roster() || !session.sender_in_roster(target) {
            return Err(OrgError::Codec("DM offer requires roster members".into()));
        }
        crate::private_dm_runtime::invite_ownership::verify_offered_invite(
            invite_uri,
            session.own_account.as_str(),
            target.as_str(),
        )
        .map_err(OrgError::Codec)?;
        let message = OrgMessage::DmOffer {
            offer_id: random_id()?,
            target: target.clone(),
            from_name: session.display_name.clone(),
            invite_uri: invite_uri.to_string(),
        };
        let mut record = session.to_record();
        upsert_link(&mut record.dm_links, target, None);
        let record = self.persist_record(record)?;
        let session = self.session_mut(org_pubkey)?;
        publish_signed(session, &message)?;
        session.dm_links = record.dm_links;
        Ok(())
    }

    /// Offer an org-bound group to a roster member over org-control.
    pub fn send_group_offer(
        &mut self,
        org_pubkey: &str,
        target: &AccountId,
        group_invite_uri: &str,
        group_label: Option<String>,
    ) -> Result<(), OrgError> {
        let session = self.session_mut(org_pubkey)?;
        let message = OrgMessage::GroupOffer {
            offer_id: random_id()?,
            target: target.clone(),
            from_name: session.display_name.clone(),
            group_label,
            group_invite_uri: group_invite_uri.to_string(),
        };
        publish_signed(session, &message)
    }

    pub(crate) fn validate_group_targets(
        &mut self,
        org_pubkey: &str,
        targets: &[AccountId],
    ) -> Result<(), OrgError> {
        self.drain_inbound();
        let session = self.session_mut(org_pubkey)?;
        if !session.in_roster() {
            return Err(OrgError::Codec("org membership is pending".into()));
        }
        if let Some(target) = targets
            .iter()
            .find(|target| !session.sender_in_roster(target))
        {
            return Err(OrgError::Codec(format!(
                "group invitation target is not in org roster: {target}"
            )));
        }
        Ok(())
    }

    /// Attach the DM session id to an org link once the DM runtime created
    /// or accepted the session. Links are never deleted on revocation — the
    /// DM outlives org membership (spec §6), the UI just badges it.
    pub fn link_dm(
        &mut self,
        org_pubkey: &str,
        account: &AccountId,
        session_id: &str,
    ) -> Result<(), OrgError> {
        let session = self.session_mut(org_pubkey)?;
        upsert_link(&mut session.dm_links, account, Some(session_id.to_string()));
        let record = session.to_record();
        self.persist_record(record).map(|_| ())
    }
}
