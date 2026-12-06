//! What the org writer decides under its transaction: what a rewrite keeps of
//! the stored record, and whether a native conversation completes an offer.
use super::org_acceptances::decode_record;
use super::PersistenceError;
use crate::org_runtime::{PendingAcceptance, PersistedOrgRecord};
use serde::Deserialize;

#[derive(Deserialize)]
struct DmState {
    session_id: String,
    signer_public: Vec<u8>,
    group_id: Vec<u8>,
}

#[derive(Deserialize)]
struct GroupState {
    group_id: String,
    signer_public: Vec<u8>,
    mls_group_id: Vec<u8>,
    joined: bool,
}

/// A rewrite keeps every resolution the stored record had, each stored
/// pending acceptance the candidate lacks and the newest removal either
/// saw; a resolved offer is never pending.
pub(super) fn merged_org_record(
    mut candidate: PersistedOrgRecord,
    stored: Option<PersistedOrgRecord>,
) -> PersistedOrgRecord {
    if let Some(stored) = stored {
        candidate.removed_at = candidate.removed_at.max(stored.removed_at);
        candidate
            .resolved_offer_ids
            .extend(stored.resolved_offer_ids);
        for (id, pending) in stored.pending_acceptances {
            candidate.pending_acceptances.entry(id).or_insert(pending);
        }
    }
    candidate
        .pending_acceptances
        .retain(|id, _| !candidate.resolved_offer_ids.contains(id));
    candidate
}

/// Whether the stored native record `bytes` is the conversation `pending`
/// accepted: the same id, the accepting signer, and its MLS group in place.
pub(super) fn native_record_completes(
    pending: &PendingAcceptance,
    bytes: &[u8],
) -> Result<bool, PersistenceError> {
    let id = pending.conversation_id();
    Ok(match pending {
        PendingAcceptance::Dm { .. } => {
            let state: DmState = decode_record(bytes)?;
            state.session_id == id
                && state.signer_public == pending.signer_public()
                && !state.group_id.is_empty()
        }
        PendingAcceptance::Group { .. } => {
            let state: GroupState = decode_record(bytes)?;
            state.group_id == id
                && state.signer_public == pending.signer_public()
                && state.joined
                && !state.mls_group_id.is_empty()
        }
    })
}

#[cfg(test)]
#[path = "org_acceptance_rules_tests.rs"]
mod tests;
