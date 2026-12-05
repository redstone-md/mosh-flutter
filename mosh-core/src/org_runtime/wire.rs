//! Room transport, signed org control messages and their wire formats.

use super::*;

/// Puts an org's room on the shared node and subscribes its control channel
/// there. Wire-identical to what a node owning that room published before, so a
/// consolidated client still talks to every already-released one.
pub(super) fn join_org_room(node: &MossNode, mesh_id: &str) -> Result<(), OrgError> {
    node.join_room(mesh_id)
        .map_err(|e| OrgError::Moss(e.to_string()))?;
    node.subscribe_room(mesh_id, &format!("{ORG_CONTROL_PREFIX}{mesh_id}"))
        .map_err(|e| OrgError::Moss(e.to_string()))?;
    node.announce_in(mesh_id);
    Ok(())
}

impl OrgRuntime {
    /// Follows "always anonymous": on, every org's room leaves Moss, as its
    /// members need not be trusted contacts; off, the rooms come back. The
    /// node moves after this.
    pub fn follow_anonymity(&mut self, hidden: bool) {
        if std::mem::replace(&mut self.rooms_hidden, hidden) == hidden {
            return;
        }
        let mut rooms = std::collections::HashSet::new();
        for (org_pubkey, session) in &self.orgs {
            if !rooms.insert(session.mesh_id.as_str()) {
                continue;
            }
            if hidden {
                leave_org_room(&session.node, &session.mesh_id, org_pubkey);
            } else if let Err(error) = join_org_room(&session.node, &session.mesh_id) {
                dlog::write(LogLevel::Warn, kinds::ROOM, org_pubkey, &error.to_string());
            }
        }
    }
}

/// The inverse of `join_org_room`. Unsubscribe first, then forget the key:
/// leaving first would strand a subscription that can no longer resolve.
pub(super) fn leave_org_room(node: &MossNode, mesh_id: &str, org_pubkey: &str) {
    let control_channel = format!("{ORG_CONTROL_PREFIX}{mesh_id}");
    if let Err(error) = node.unsubscribe_room(mesh_id, &control_channel) {
        dlog::write(
            LogLevel::Warn,
            kinds::ROOM,
            org_pubkey,
            &format!("org could not unsubscribe its control channel: {error}"),
        );
    }
    if let Err(error) = node.leave_room(mesh_id) {
        dlog::write(
            LogLevel::Warn,
            kinds::ROOM,
            org_pubkey,
            &format!("org could not leave its room: {error}"),
        );
    }
}

pub(super) fn publish_signed(session: &OrgSession, message: &OrgMessage) -> Result<(), OrgError> {
    let payload = serde_json::to_vec(message).map_err(|e| OrgError::Codec(e.to_string()))?;
    let env = org_envelope::sign(&session.signer, &session.ctx(), &payload);
    let wire = OrgWire::Signed {
        payload_b64: encode(&env.payload),
        peer_id: env.peer_id,
        sig_b64: encode(&env.sig),
    };
    let bytes = serde_json::to_vec(&wire).map_err(|e| OrgError::Codec(e.to_string()))?;
    // Best-effort: an org control frame repeats on the roster cadence, so an
    // org whose mesh has not formed yet is not a failure to hand back.
    session
        .node
        .publish_room_best_effort(&session.mesh_id, &session.control_channel, &bytes)
        .map_err(|e| OrgError::Moss(e.to_string()))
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
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(super) enum OrgMessage {
    Hello {
        #[serde(rename = "moss_peer_id")]
        account: AccountId,
        display_name: String,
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
