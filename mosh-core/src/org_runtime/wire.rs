//! Signed org control messages and their wire formats.

use super::*;

/// `message` signed by this member, as it goes on the wire.
pub(super) fn signed_bytes(session: &OrgSession, message: &OrgMessage) -> Option<Vec<u8>> {
    let payload = serde_json::to_vec(message).ok()?;
    let env = org_envelope::sign(&session.signer, &session.ctx(), &payload);
    let wire = OrgWire::Signed {
        payload_b64: encode(&env.payload),
        peer_id: env.peer_id,
        sig_b64: encode(&env.sig),
    };
    serde_json::to_vec(&wire).ok()
}

/// Best-effort: an org control frame repeats on the roster cadence, so an
/// org whose members cannot be reached yet is not a failure to hand back.
pub(super) fn publish_signed(session: &OrgSession, message: &OrgMessage) -> Result<(), OrgError> {
    let bytes = signed_bytes(session, message)
        .ok_or_else(|| OrgError::Codec("org message did not encode".into()))?;
    session.publish(&bytes)
}

pub(super) fn encode(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
}

pub(super) fn decode(encoded: &str) -> Result<Vec<u8>, OrgError> {
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        .map_err(|e| OrgError::Codec(e.to_string()))
}

pub(super) fn random_id() -> Result<String, OrgError> {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| OrgError::Codec(e.to_string()))?;
    Ok(hex::encode(bytes))
}

pub(super) fn upsert_link(
    links: &mut Vec<OrgDmLink>,
    account: &AccountId,
    session_id: Option<String>,
) {
    if let Some(link) = links.iter_mut().find(|link| link.account_id == *account) {
        // Never downgrade a known session id back to None on a re-offer.
        if session_id.is_some() {
            link.session_id = session_id;
        }
        return;
    }
    links.push(OrgDmLink {
        account_id: account.to_string(),
        session_id,
    });
}

/// Roster bytes authenticate themselves; other messages require OrgSigned.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(super) enum OrgWire {
    Roster {
        roster_b64: String,
    },
    Signed {
        payload_b64: String,
        peer_id: String,
        sig_b64: String,
    },
    /// Members' signed Hellos, each the `Signed` frame it came in, passed
    /// on so every member learns where the others answer (ADR 0059). Old
    /// clients drop the unknown variant.
    Hellos {
        hellos: Vec<String>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(super) enum OrgMessage {
    Hello {
        #[serde(rename = "moss_peer_id")]
        account: AccountId,
        display_name: String,
        #[serde(flatten)]
        route: super::routes::HelloRoute,
    },
    /// Roster-driven DM bootstrap (spec §4): carries a regular DM invite URI
    /// so both sides land in the existing create/accept machinery. Accepted
    /// only from verified roster members, accept-once by `offer_id`.
    DmOffer {
        offer_id: String,
        #[serde(rename = "target_peer_id")]
        target: AccountId,
        from_name: String,
        invite_uri: String,
    },
    /// Invitation into an org-bound group (spec §5): only roster members
    /// receive offers; the invite URI feeds the normal group join flow.
    GroupOffer {
        offer_id: String,
        #[serde(rename = "target_peer_id")]
        target: AccountId,
        from_name: String,
        group_label: Option<String>,
        group_invite_uri: String,
    },
    /// The room secret, sealed to each roster member's account key
    /// (`room.rs`), and the roster version the sender held: a sender that
    /// saw a removal never hands on a secret the removed account knows.
    /// Old clients drop the unknown kind, and send no version.
    Room {
        sealed: std::collections::BTreeMap<AccountId, String>,
        #[serde(default)]
        roster: u64,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct PersistedOrgRecord {
    pub(crate) org_pubkey: String,
    pub(crate) org_name: String,
    pub(crate) mesh_id: String,
    pub(crate) display_name: String,
    pub(crate) listen_port: u16,
    pub(crate) static_peer: Option<String>,
    #[serde(default)]
    pub(crate) dm_links: Vec<OrgDmLink>,
    /// Dismissed offers and acceptances whose native conversation is durable.
    #[serde(default)]
    pub(crate) resolved_offer_ids: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub(crate) pending_acceptances: std::collections::BTreeMap<String, PendingAcceptance>,
    /// The onion the bundle's org key signed for newcomers to knock at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) door: Option<OrgDoor>,
    /// The secret the org's room on Moss is named after (`room.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) room: Option<crate::room_secret::RoomSecret>,
    /// The newest roster version an account may have left at
    /// (`room.rs`). None in a record from a build that kept none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) removed_at: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Org frames and stored links keep the names older builds sign and read.
    #[test]
    fn accounts_travel_under_their_frozen_names() {
        let hello = serde_json::to_value(OrgMessage::Hello {
            account: "aa".into(),
            display_name: "Ann".into(),
            route: Default::default(),
        })
        .unwrap();
        let offer = serde_json::to_value(OrgMessage::DmOffer {
            offer_id: "o".into(),
            target: "bb".into(),
            from_name: "Ann".into(),
            invite_uri: "mosh://dm".into(),
        })
        .unwrap();
        let link = serde_json::to_value(OrgDmLink {
            account_id: "cc".into(),
            session_id: None,
        })
        .unwrap();

        assert_eq!(hello["moss_peer_id"], "aa");
        assert_eq!(offer["target_peer_id"], "bb");
        assert_eq!(link["peer_id"], "cc");
    }
}
