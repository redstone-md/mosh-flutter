use super::*;
use crate::account_id::AccountId;
use crate::private_dm_runtime::PrivateDmRuntime;
use crate::private_group_runtime::PrivateGroupRuntime;

pub(super) fn create_and_offer_dm(
    org: &mut OrgRuntime,
    dm: &mut PrivateDmRuntime,
    org_pubkey: &str,
    target: &AccountId,
    request: StartSessionRequest,
) -> Result<InviteCreated, ConversationBridgeError> {
    let invite = dm.create_targeted_invite(request, target.as_str())?;
    if let Err(error) = org.send_dm_offer(org_pubkey, target, &invite.invite_uri) {
        let _ = dm.close_session(&invite.session_id);
        return Err(error.into());
    }
    // Publication succeeded: subsequent persistence errors must leave the invite usable.
    org.link_dm(org_pubkey, target, &invite.session_id)?;
    Ok(invite)
}

pub(super) fn accept_and_link_dm(
    org: &mut OrgRuntime,
    dm: &mut PrivateDmRuntime,
    org_pubkey: &str,
    offer_id: &str,
    request: AcceptInviteRequest,
) -> Result<SessionSnapshot, ConversationBridgeError> {
    let recovery = org.offer_recovery(org_pubkey, offer_id)?;
    let id = dm.prepare_invite_restoring(request, recovery)?;
    if let Err(error) = register_prepared_dm(org, dm, org_pubkey, offer_id, &id) {
        dm.discard_prepared_join(&id);
        return Err(error);
    }
    if let Err(error) = dm.publish_prepared_join(&id) {
        dm.discard_prepared_join(&id);
        org.reexpose_acceptance(org_pubkey, offer_id);
        return Err(error.into());
    }
    // Native persistence retires the intent atomically; no org write follows it.
    dm.poll_session(&id).map_err(Into::into)
}

fn register_prepared_dm(
    org: &mut OrgRuntime,
    dm: &mut PrivateDmRuntime,
    org_pubkey: &str,
    offer_id: &str,
    id: &str,
) -> Result<(), ConversationBridgeError> {
    let signer = dm.session_signer_public(id)?;
    let recovery = dm.join_recovery(id)?;
    org.complete_dm_offer(org_pubkey, offer_id, id, signer, recovery)
        .map_err(Into::into)
}

pub(super) fn create_and_offer_group(
    org: &mut OrgRuntime,
    groups: &mut PrivateGroupRuntime,
    org_pubkey: &str,
    targets: &[AccountId],
    request: CreateGroupRequest,
) -> Result<GroupCreated, ConversationBridgeError> {
    org.validate_group_targets(org_pubkey, targets)?;
    let created = groups.create_group(request)?;
    offer_created_group(org_pubkey, targets, |target| {
        org.send_group_offer(
            org_pubkey,
            target,
            &created.invite_uri,
            created.label.clone(),
        )
    });
    Ok(created)
}

/// Creation is durable before publication; retain its result and try every peer.
pub(super) fn offer_created_group(
    org_pubkey: &str,
    targets: &[AccountId],
    mut publish: impl FnMut(&AccountId) -> Result<(), OrgError>,
) {
    for target in targets {
        if let Err(error) = publish(target) {
            crate::diagnostics_log::write(
                crate::diagnostics_log::LogLevel::Warn,
                crate::diagnostics_log::kinds::PUBLISH,
                org_pubkey,
                &format!("group invitation to {target} failed: {error}"),
            );
        }
    }
}

pub(crate) fn accept_and_join_group(
    org: &mut OrgRuntime,
    groups: &mut PrivateGroupRuntime,
    org_pubkey: &str,
    offer_id: &str,
    request: JoinGroupRequest,
) -> Result<GroupSnapshot, ConversationBridgeError> {
    let recovery = org.offer_recovery(org_pubkey, offer_id)?;
    let id = groups.prepare_group_restoring(request, recovery)?;
    if let Err(error) = register_prepared_group(org, groups, org_pubkey, offer_id, &id) {
        groups.discard_prepared_join(&id);
        return Err(error);
    }
    if let Err(error) = groups.publish_prepared_join(&id) {
        groups.discard_prepared_join(&id);
        org.reexpose_acceptance(org_pubkey, offer_id);
        return Err(error.into());
    }
    groups.poll(&id).map_err(Into::into)
}

pub(crate) fn register_prepared_group(
    org: &mut OrgRuntime,
    groups: &mut PrivateGroupRuntime,
    org_pubkey: &str,
    offer_id: &str,
    id: &str,
) -> Result<(), ConversationBridgeError> {
    let signer = groups.group_signer_public(id)?;
    let recovery = groups.join_recovery(id)?;
    org.complete_group_offer(org_pubkey, offer_id, id, signer, recovery)
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    mod offer_created_group {
        use super::super::*;

        #[test]
        fn a_refused_first_recipient() {
            let targets = vec![AccountId::from("bob"), AccountId::from("cleo")];
            let mut attempts = Vec::new();

            offer_created_group("org", &targets, |target| {
                attempts.push(target.to_string());
                match target.as_str() {
                    "bob" => Err(OrgError::Moss("first invitation refused".into())),
                    _ => Ok(()),
                }
            });

            assert_eq!(attempts, ["bob", "cleo"]);
        }
    }
}
