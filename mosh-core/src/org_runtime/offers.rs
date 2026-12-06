//! Mosh+ offers a member sends inside the org, checked against the roster.

use super::*;

impl OrgSession {
    pub(super) fn receive_dm_offer(
        &mut self,
        sender: &AccountId,
        target: AccountId,
        id: String,
        name: String,
        uri: String,
    ) {
        if crate::private_dm_runtime::invite_ownership::verify_offered_invite(
            &uri,
            sender.as_str(),
            target.as_str(),
        )
        .is_err()
            || !self.accept_offer(sender, &target, &id, "dm")
        {
            return;
        }
        self.dm_offers.push(OrgDmOfferView {
            offer_id: id,
            from_account_id: sender.to_string(),
            from_name: name,
            invite_uri: uri,
        });
    }

    /// Deduplicate live offers; durable resolutions also survive a restart.
    pub(super) fn accept_offer(
        &mut self,
        sender: &AccountId,
        target: &AccountId,
        id: &str,
        kind: &str,
    ) -> bool {
        if *target != self.own_account {
            return false;
        }
        if !self.sender_in_roster(sender) {
            dlog::write(
                LogLevel::Warn,
                kinds::OFFER,
                &self.org_pubkey,
                &format!("org {kind} offer from non-member {sender} dropped"),
            );
            return false;
        }
        !self.resolved_offer_ids.contains(id) && self.seen_offer_ids.insert(id.to_string())
    }
}
