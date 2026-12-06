//! Verified roster state, authenticated offers and snapshot views.

use super::*;

impl OrgSession {
    pub(super) fn to_record(&self) -> PersistedOrgRecord {
        PersistedOrgRecord {
            org_pubkey: self.org_pubkey.clone(),
            org_name: self.org_name.clone(),
            mesh_id: self.mesh_id.clone(),
            display_name: self.display_name.clone(),
            listen_port: self.listen_port,
            static_peer: self.static_peer.clone(),
            dm_links: self.dm_links.clone(),
            resolved_offer_ids: self.resolved_offer_ids.clone(),
            pending_acceptances: self.pending_acceptances.clone(),
            door: self.door.clone(),
            room: self.room.secret.clone(),
            removed_at: Some(self.room.removed_at),
        }
    }

    pub(super) fn in_roster(&self) -> bool {
        self.sender_in_roster(&self.own_account)
    }

    pub(super) fn snapshot(&self) -> OrgSnapshot {
        OrgSnapshot {
            org_pubkey: self.org_pubkey.clone(),
            org_name: self.org_name.clone(),
            mesh_id: self.mesh_id.clone(),
            own_account_id: self.own_account.to_string(),
            confirmation_code: org_signing::confirmation_code(&self.own_account),
            in_roster: self.in_roster(),
            roster_version: self.roster.as_ref().map(|r| r.version),
            members: self
                .roster
                .iter()
                .flat_map(|roster| &roster.members)
                .map(|member| OrgMemberView {
                    account_id: member.account_id.to_string(),
                    name: member.name.clone(),
                    role: member.role.clone(),
                    is_self: member.account_id == self.own_account,
                })
                .collect(),
            dm_offers: self.dm_offers.clone(),
            group_offers: self.group_offers.clone(),
            dm_links: self.dm_links.clone(),
            anonymous: self.rooms.tor_only(&self.mesh_id),
        }
    }

    pub(super) fn ctx(&self) -> OrgContext<'_> {
        OrgContext {
            org_pubkey: &self.org_pubkey,
            mesh_id: &self.mesh_id,
            channel_kind: ORG_CHANNEL_KIND,
        }
    }

    /// Announce ourselves to whoever holds the roster. Failures are
    /// non-fatal: the hello re-fires on every poll until we appear in the
    /// roster, which doubles as the retry loop.
    pub(super) fn publish_hello(&self) {
        if let Err(error) = publish_signed(self, &self.hello()) {
            dlog::write(
                LogLevel::Warn,
                kinds::PUBLISH,
                &self.org_pubkey,
                &format!("org hello publish failed: {error}"),
            );
        }
    }

    /// One inbound frame from `org-control/<mesh_id>`. Never fails the
    /// caller: bad frames are logged and dropped (spec Error handling).
    pub(super) fn ingest_payload(&mut self, persistence: Option<&Persistence>, payload: &[u8]) {
        let wire: OrgWire = match serde_json::from_slice(payload) {
            Ok(wire) => wire,
            Err(_) => return,
        };
        match wire {
            OrgWire::Roster { roster_b64 } => {
                let Ok(bytes) = decode(&roster_b64) else {
                    return;
                };
                self.absorb_roster_bytes(persistence, &bytes);
            }
            OrgWire::Signed { .. } => {
                let Some((sender, message)) = self.verified(&wire) else {
                    return;
                };
                if let OrgMessage::Hello { route, .. } = message {
                    self.hear_hello(&sender, route, payload, false);
                } else {
                    self.handle_message(&sender, message);
                }
            }
            OrgWire::Hellos { hellos } => {
                for frame in hellos.iter().filter_map(|frame| decode(frame).ok()) {
                    let Some(wire) = serde_json::from_slice(&frame).ok() else {
                        continue;
                    };
                    if let Some((sender, OrgMessage::Hello { route, .. })) = self.verified(&wire) {
                        self.hear_hello(&sender, route, &frame, true);
                    }
                }
            }
        }
    }

    /// The sender and message of a signed frame whose envelope verifies.
    fn verified(&self, wire: &OrgWire) -> Option<(AccountId, OrgMessage)> {
        let OrgWire::Signed {
            payload_b64,
            peer_id,
            sig_b64,
        } = wire
        else {
            return None;
        };
        let env = OrgSigned {
            payload: decode(payload_b64).ok()?,
            peer_id: peer_id.clone(),
            sig: decode(sig_b64).ok()?,
        };
        if org_envelope::verify(&env, &self.ctx()).is_err() {
            dlog::write(
                LogLevel::Warn,
                kinds::VERIFY,
                &self.control_channel,
                "org envelope verify failed",
            );
            return None;
        }
        let message = serde_json::from_slice(&env.payload).ok()?;
        Some((AccountId::new(env.peer_id), message))
    }

    /// Sender-auth rule: `Hello` is exempt from the roster gate (it is by
    /// definition sent by not-yet-members; the envelope still proves key
    /// possession, and the membership decision is the admin CLI's). Every
    /// other message requires the verified sender to be a roster member.
    pub(super) fn handle_message(&mut self, sender: &AccountId, message: OrgMessage) {
        match message {
            // Heard with its frame, which members pass on.
            OrgMessage::Hello { .. } => {}
            OrgMessage::DmOffer {
                offer_id,
                target,
                from_name,
                invite_uri,
            } => {
                self.receive_dm_offer(sender, target, offer_id, from_name, invite_uri);
            }
            OrgMessage::GroupOffer {
                offer_id,
                target,
                from_name,
                group_label,
                group_invite_uri,
            } => {
                if !self.accept_offer(sender, &target, &offer_id, "group") {
                    return;
                }
                self.group_offers.push(OrgGroupOfferView {
                    offer_id,
                    from_account_id: sender.to_string(),
                    from_name,
                    group_label,
                    group_invite_uri,
                });
            }
            OrgMessage::Room { sealed, roster } => self.adopt_room(sender, &sealed, roster),
        }
    }

    pub(super) fn sender_in_roster(&self, sender: &AccountId) -> bool {
        self.roster
            .as_ref()
            .is_some_and(|r| r.members.iter().any(|m| m.account_id == *sender))
    }
}
