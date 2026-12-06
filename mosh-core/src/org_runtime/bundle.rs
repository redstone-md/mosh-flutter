//! The `mosh://org` bundle: which org, where it gossips, and the door a
//! newcomer knocks at over Tor (ADR 0059).
//!
//! An org with a member the user does not trust stays off Moss, so a joiner
//! has no room to say hello in. The bundle therefore names a door, signed
//! with the org key: the account and onion of a member that answers
//! newcomers. A door the org key did not sign is ignored, so a leaked
//! bundle cannot be rewritten to send joiners elsewhere.

use super::*;
use ed25519_dalek::Signer;

const DOOR_DOMAIN: &str = "mosh-org-door-v1";
/// The query keys that name a door.
const DOOR_KEYS: [&str; 3] = ["door", "door_onion", "door_sig"];

/// The member a newcomer reaches while the org is off Moss.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgDoor {
    pub account: AccountId,
    pub onion: OnionAddress,
}

/// `mosh://org?mesh=<org_mesh_id>&name=<label>[&door=<account>&door_onion=<onion>&door_sig=<hex>]#org=<org_pubkey_64hex>`.
/// The fragment carries the trust anchor, the query only routing — same
/// split as DM invites, so a logged/leaked URL without its fragment does
/// not identify the org key.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedOrgBundle {
    pub org_pubkey: String,
    pub org_name: String,
    pub mesh_id: String,
    /// The door, when the org key signed it.
    pub door: Option<OrgDoor>,
}

impl ParsedOrgBundle {
    pub fn parse(uri: &str) -> Result<Self, OrgError> {
        if !uri.starts_with(ORG_BUNDLE_PREFIX) {
            return Err(OrgError::InvalidBundle("not a mosh://org URI".into()));
        }
        let url =
            url::Url::parse(uri).map_err(|e| OrgError::InvalidBundle(format!("parse: {e}")))?;
        let mesh_id = query(&url, "mesh")?;
        let org_name = query(&url, "name")?;
        let fragment = url
            .fragment()
            .ok_or_else(|| OrgError::InvalidBundle("missing #org fragment".into()))?;
        let org_pubkey = fragment
            .strip_prefix("org=")
            .ok_or_else(|| OrgError::InvalidBundle("fragment is not org=<pubkey>".into()))?
            .to_ascii_lowercase();
        if org_pubkey.len() != 64 || !org_pubkey.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(OrgError::InvalidBundle(
                "org pubkey must be 64 hex chars".into(),
            ));
        }
        let door = signed_door(&url, &org_pubkey, &mesh_id);
        Ok(Self {
            org_pubkey,
            org_name,
            mesh_id,
            door,
        })
    }
}

/// The door the bundle names, if the org key signed it for this mesh.
fn signed_door(url: &url::Url, org_pubkey: &str, mesh_id: &str) -> Option<OrgDoor> {
    let door = OrgDoor {
        account: AccountId::new(query(url, "door").ok()?.to_ascii_lowercase()),
        onion: query(url, "door_onion").ok()?.parse().ok()?,
    };
    let signature = query(url, "door_sig").ok()?;
    let claim = door_claim(org_pubkey, mesh_id, &door)?;
    crate::signature_verification::verify(org_pubkey, &signature, &claim)
        .ok()
        .map(|()| door)
}

/// `bundle` with `door` in place of any door it named, signed by the org
/// key. The org's admin tool signs the same bytes.
pub fn with_door(bundle: &str, door: &OrgDoor, org_key: &SigningKey) -> Result<String, OrgError> {
    let parsed = ParsedOrgBundle::parse(bundle)?;
    let claim = door_claim(&parsed.org_pubkey, &parsed.mesh_id, door)
        .ok_or_else(|| OrgError::Codec("door claim did not encode".into()))?;
    let signature = org_key.sign(&claim);
    let mut url =
        url::Url::parse(bundle).map_err(|e| OrgError::InvalidBundle(format!("parse: {e}")))?;
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| !DOOR_KEYS.contains(&key.as_ref()))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(kept)
        .append_pair("door", door.account.as_str())
        .append_pair("door_onion", &door.onion.to_string())
        .append_pair("door_sig", &hex::encode(signature.to_bytes()));
    Ok(url.to_string())
}

fn door_claim(org_pubkey: &str, mesh_id: &str, door: &OrgDoor) -> Option<Vec<u8>> {
    let onion = door.onion.to_string();
    serde_json::to_vec(&(
        DOOR_DOMAIN,
        org_pubkey,
        mesh_id,
        door.account.as_str(),
        onion,
    ))
    .ok()
}

pub(super) fn query(url: &url::Url, key: &str) -> Result<String, OrgError> {
    url.query_pairs()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| OrgError::InvalidBundle(format!("missing {key}")))
}
