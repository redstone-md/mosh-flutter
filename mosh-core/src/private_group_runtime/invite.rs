//! Group invite parsing, labels and URI construction.

use super::*;
use crate::private_dm_runtime::RoomMember;

#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct ParsedGroupInvite {
    pub(super) mesh_id: String,
    pub(super) group_id: String,
    pub(super) creator_fingerprint: String,
    pub(super) label: Option<String>,
    /// Who handed the invitation out and where its onion answers, for a
    /// joiner that reaches it over Tor (ADR 0059).
    pub(super) inviter: Option<RoomMember>,
    /// Whether the inviter's account signed that claim for this group. An
    /// unsigned or forged one is dialled over Tor but never trusted.
    pub(super) inviter_signed: bool,
}

impl ParsedGroupInvite {
    pub(super) fn parse(raw: &str) -> Result<Self, PrivateGroupError> {
        let url = url::Url::parse(raw)
            .map_err(|error| PrivateGroupError::InvalidInvite(error.to_string()))?;
        if url.scheme() != "mosh" || url.host_str() != Some("group") {
            return Err(PrivateGroupError::InvalidInvite("wrong scheme".to_string()));
        }
        let mesh = query(&url, "mesh")?;
        let group = query(&url, "group")?;
        let fingerprint = url.fragment().unwrap_or_default().replace("fp=", "");
        if fingerprint.is_empty() {
            return Err(PrivateGroupError::InvalidInvite(
                "missing creator fingerprint".to_string(),
            ));
        }
        if fingerprint.len() != INVITE_FINGERPRINT_LEN
            || !fingerprint.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(PrivateGroupError::InvalidInvite(
                "fingerprint must be 32 hex chars".to_string(),
            ));
        }
        let fingerprint = fingerprint.to_ascii_uppercase();
        let label = optional_query(&url, "name");
        let inviter = optional_query(&url, "account").map(|account| {
            RoomMember::new(
                AccountId::new(account.to_lowercase()),
                optional_query(&url, "onion").and_then(|onion| onion.parse().ok()),
            )
        });
        let inviter_signed = inviter.as_ref().is_some_and(|inviter| {
            optional_query(&url, "proof").is_some_and(|proof| {
                let claim = inviter_claim(&mesh, &group, inviter);
                crate::signature_verification::verify(inviter.account.as_str(), &proof, &claim)
                    .is_ok()
            })
        });
        Ok(Self {
            mesh_id: mesh,
            group_id: group,
            creator_fingerprint: fingerprint,
            label: label.and_then(sanitize_label_str),
            inviter,
            inviter_signed,
        })
    }
}

pub(super) fn build_invite_uri(
    mesh_id: &str,
    group_id: &str,
    fingerprint: &str,
    label: &Option<String>,
) -> String {
    match label.as_ref().and_then(|value| {
        let encoded = url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>();
        if encoded.is_empty() {
            None
        } else {
            Some(encoded)
        }
    }) {
        Some(encoded) => format!(
            "{INVITE_PREFIX}?mesh={mesh_id}&group={group_id}&name={encoded}#fp={fingerprint}"
        ),
        None => format!("{INVITE_PREFIX}?mesh={mesh_id}&group={group_id}#fp={fingerprint}"),
    }
}

/// `uri` with the inviter's account and onion added, signed by `account`
/// for this group so nobody can name a trusted contact in a forged one.
pub(super) fn naming_inviter(uri: &str, inviter: &RoomMember, account: &SigningKey) -> String {
    let Ok(mut url) = url::Url::parse(uri) else {
        return uri.to_string();
    };
    let (Ok(mesh), Ok(group)) = (query(&url, "mesh"), query(&url, "group")) else {
        return uri.to_string();
    };
    let proof = ed25519_dalek::Signer::sign(account, &inviter_claim(&mesh, &group, inviter));
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("account", inviter.account.as_str());
        if let Some(onion) = inviter.onion {
            query.append_pair("onion", &onion.to_string());
        }
        query.append_pair("proof", &hex::encode(proof.to_bytes()));
    }
    url.to_string()
}

/// What the inviter signs: this account answers for this group's invitation
/// at this onion.
fn inviter_claim(mesh: &str, group: &str, inviter: &RoomMember) -> Vec<u8> {
    let onion = inviter.onion.map(|onion| onion.to_string());
    let claim = (
        "mosh-group-inviter-v1",
        mesh,
        group,
        inviter.account.as_str(),
        onion,
    );
    serde_json::to_vec(&claim).unwrap_or_default()
}

pub(super) fn sanitize_label(raw: Option<String>) -> Result<Option<String>, PrivateGroupError> {
    Ok(raw.and_then(sanitize_label_str))
}

pub(super) fn sanitize_label_str(raw: String) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(MAX_LABEL_LEN).collect();
    Some(truncated)
}

pub(super) fn query(url: &url::Url, key: &str) -> Result<String, PrivateGroupError> {
    optional_query(url, key)
        .ok_or_else(|| PrivateGroupError::InvalidInvite(format!("missing {key}")))
}

pub(super) fn optional_query(url: &url::Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
#[path = "invite_tests.rs"]
mod tests;
