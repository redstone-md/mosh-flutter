//! Organization runtime (spec §3): each joined org is a room on the process's
//! one moss node, roster gossip on `org-control/<mesh_id>`, and the member side
//! of the join flow. The org itself is a signed document, not a server — this
//! runtime only verifies and reacts; all authority lives in the roster
//! signature. The room sits behind the same route policy as groups, so an
//! org with a member the user does not trust stays off Moss (ADR 0059).

use flutter_rust_bridge::frb;
use std::collections::HashMap;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use crate::account_id::AccountId;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::inbox;
use crate::moss_ffi::MossFfiRuntime;
use crate::onion_address::OnionAddress;
use crate::org_envelope::{self, OrgContext, OrgSigned};
use crate::org_roster::{self, Roster, RosterError};
use crate::org_signing;
use crate::persistence::Persistence;
use crate::private_dm_runtime::{DmTransport, MossDmTransport};
use crate::shared_node::SharedMossNode;

const ORG_CONTROL_PREFIX: &str = "org-control/";

/// Whether `channel` carries an org's control frames, over Moss or Tor.
pub(crate) fn is_org_channel(channel: &str) -> bool {
    channel.starts_with(ORG_CONTROL_PREFIX)
}

/// The org's own inbound queue, claimed once for the process.
fn org_inbox() -> &'static inbox::Inbox {
    static INBOX: std::sync::OnceLock<inbox::Inbox> = std::sync::OnceLock::new();
    INBOX.get_or_init(|| inbox::register(is_org_channel))
}
const ORG_CHANNEL_KIND: &str = "org-control";
const ORG_BUNDLE_PREFIX: &str = "mosh://org";

#[derive(Debug, Clone, Deserialize)]
pub struct JoinOrgRequest {
    pub bundle_uri: String,
    pub display_name: String,
    pub listen_port: u16,
    pub static_peer: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrgMemberView {
    pub account_id: String,
    pub name: String,
    pub role: String,
    pub is_self: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgDmOfferView {
    pub offer_id: String,
    #[serde(rename = "from_peer_id")]
    pub from_account_id: String,
    pub from_name: String,
    pub invite_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgDmLink {
    #[serde(rename = "peer_id")]
    pub account_id: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgGroupOfferView {
    pub offer_id: String,
    #[serde(rename = "from_peer_id")]
    pub from_account_id: String,
    pub from_name: String,
    pub group_label: Option<String>,
    pub group_invite_uri: String,
}

#[frb(non_opaque)]
#[derive(Debug, Clone, Serialize)]
pub struct OrgSnapshot {
    pub org_pubkey: String,
    pub org_name: String,
    pub mesh_id: String,
    pub own_account_id: String,
    pub confirmation_code: String,
    pub in_roster: bool,
    pub roster_version: Option<u64>,
    pub members: Vec<OrgMemberView>,
    pub dm_offers: Vec<OrgDmOfferView>,
    pub group_offers: Vec<OrgGroupOfferView>,
    pub dm_links: Vec<OrgDmLink>,
    /// The org's room goes through Tor only, so no member sees this
    /// device's IP.
    #[frb(default = false)]
    pub anonymous: bool,
}

#[derive(Debug)]
pub enum OrgError {
    InvalidBundle(String),
    Duplicate(String),
    NotJoined(String),
    IdentityUnavailable,
    Moss(String),
    Persistence(String),
    Codec(String),
}

impl std::fmt::Display for OrgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidBundle(why) => write!(f, "invalid org bundle: {why}"),
            Self::Duplicate(org) => write!(f, "already joined org {org}"),
            Self::NotJoined(org) => write!(f, "not joined to org {org}"),
            Self::IdentityUnavailable => {
                write!(f, "moss identity unavailable; cannot sign org messages")
            }
            Self::Moss(e) => write!(f, "moss error: {e}"),
            Self::Persistence(e) => write!(f, "persistence error: {e}"),
            Self::Codec(e) => write!(f, "codec error: {e}"),
        }
    }
}

impl std::error::Error for OrgError {}

struct OrgSession {
    org_pubkey: String,
    org_name: String,
    mesh_id: String,
    display_name: String,
    listen_port: u16,
    static_peer: Option<String>,
    /// The org's room, behind the route policy where the app runs one.
    rooms: Arc<dyn DmTransport>,
    /// Where a newcomer knocks while the org is off Moss (`bundle.rs`).
    door: Option<OrgDoor>,
    heard: routes::HeardHellos,
    room: room::OrgRoom,
    control_channel: String,
    signer: SigningKey,
    own_account: AccountId,
    roster: Option<Roster>,
    /// The exact verified bytes behind `roster` — republished verbatim so
    /// the org signature stays valid (re-serializing could reorder fields).
    roster_bytes: Option<Vec<u8>>,
    dm_offers: Vec<OrgDmOfferView>,
    group_offers: Vec<OrgGroupOfferView>,
    dm_links: Vec<OrgDmLink>,
    seen_offer_ids: std::collections::HashSet<String>,
    resolved_offer_ids: std::collections::BTreeSet<String>,
    pending_acceptances: std::collections::BTreeMap<String, PendingAcceptance>,
    #[cfg(test)]
    roster_publishes: u32,
}

pub struct OrgRuntime {
    // The one moss node this process runs. Every joined org is a room on it,
    // not a node of its own — see `shared_node` for why more than one is
    // actively harmful.
    shared_node: Arc<SharedMossNode>,
    rooms: Arc<dyn DmTransport>,
    /// A test net hands its frames back through `rooms` (`rooms.rs`).
    inbound_from_rooms: bool,
    persistence: Option<Arc<Persistence>>,
    orgs: HashMap<String, OrgSession>,
}

impl OrgRuntime {
    fn session_mut(&mut self, key: &str) -> Result<&mut OrgSession, OrgError> {
        self.orgs
            .get_mut(key)
            .ok_or_else(|| OrgError::NotJoined(key.to_string()))
    }

    pub fn join_org(&mut self, request: JoinOrgRequest) -> Result<OrgSnapshot, OrgError> {
        let bundle = ParsedOrgBundle::parse(&request.bundle_uri)?;
        if self.orgs.contains_key(&bundle.org_pubkey) {
            return Err(OrgError::Duplicate(bundle.org_pubkey));
        }
        self.shared_node
            .acquire(request.listen_port, request.static_peer.clone())
            .map_err(|e| OrgError::Moss(e.to_string()))?;
        let record = PersistedOrgRecord {
            org_pubkey: bundle.org_pubkey.clone(),
            org_name: bundle.org_name.clone(),
            mesh_id: bundle.mesh_id.clone(),
            display_name: request.display_name.clone(),
            listen_port: request.listen_port,
            static_peer: request.static_peer.clone(),
            dm_links: Vec::new(),
            resolved_offer_ids: Default::default(),
            pending_acceptances: Default::default(),
            door: bundle.door,
            room: None,
            removed_at: Some(0),
        };
        // Read AFTER node start: on a truly fresh install the keystore only
        // receives the identity when the first node comes up.
        let session = match self.signing_key() {
            Ok(signer) => self.build_session(record, signer),
            Err(error) => {
                self.shared_node.release();
                return Err(error);
            }
        };
        let opened = session
            .open_room()
            .and_then(|()| self.persist_record(session.to_record()));
        if let Err(error) = opened {
            self.close_org_room(&session);
            return Err(error);
        }
        session.publish_hello();
        let snapshot = session.snapshot();
        self.orgs.insert(session.org_pubkey.clone(), session);
        Ok(snapshot)
    }

    pub fn leave_org(&mut self, org_pubkey: &str) -> Result<(), OrgError> {
        let session = self
            .orgs
            .remove(org_pubkey)
            .ok_or_else(|| OrgError::NotJoined(org_pubkey.to_string()))?;
        // On a shared node dropping the session no longer ends its
        // subscription — the node lives on for the other orgs, so leaving has
        // to be said out loud or a left org keeps receiving roster gossip.
        self.close_org_room(&session);
        if let Some(p) = self.persistence.as_ref() {
            p.delete_org(org_pubkey)
                .map_err(|e| OrgError::Persistence(e.to_string()))?;
        }
        Ok(())
    }

    pub fn poll(&mut self, org_pubkey: &str) -> Result<OrgSnapshot, OrgError> {
        self.drain_inbound();
        self.refresh_acceptances();
        let session = self
            .orgs
            .get_mut(org_pubkey)
            .ok_or_else(|| OrgError::NotJoined(org_pubkey.to_string()))?;
        session.turn(crate::conversation::now_ms());
        let snapshot = session.snapshot();
        // The secret is written on its own; a refused write tries again on
        // the next poll and does not fail this one.
        if session.room.take_dirty() {
            let record = session.to_record();
            if let Err(error) = self.persist_record(record) {
                dlog::write(
                    LogLevel::Warn,
                    kinds::PERSIST,
                    org_pubkey,
                    &error.to_string(),
                );
                if let Some(session) = self.orgs.get_mut(org_pubkey) {
                    session.room.dirty = true;
                }
            }
        }
        Ok(snapshot)
    }

    pub fn list(&mut self) -> Vec<OrgSnapshot> {
        self.drain_inbound();
        self.refresh_acceptances();
        let mut out: Vec<OrgSnapshot> = self.orgs.values().map(OrgSession::snapshot).collect();
        out.sort_by(|a, b| a.org_name.cmp(&b.org_name));
        out
    }

    /// Deterministic inbound injection for tests — same code path as
    /// `drain_inbound` without depending on gossip delivery timing.
    #[cfg(test)]
    fn ingest_for_test(&mut self, org_pubkey: &str, payload: &[u8]) {
        let persistence = self.persistence.clone();
        if let Some(session) = self.orgs.get_mut(org_pubkey) {
            session.ingest_payload(persistence.as_deref(), payload);
        }
    }
}

#[cfg(test)]
#[path = "org_runtime_tests.rs"]
mod tests;

pub(crate) use acceptance::{PendingAcceptance, PendingJoinRecovery};
pub use bundle::{with_door, OrgDoor, ParsedOrgBundle};
pub(crate) use wire::PersistedOrgRecord;
use wire::*;

mod acceptance;
mod actions;
mod bundle;
mod offers;
mod room;
mod rooms;
mod roster_sync;
mod routes;
mod session;
mod storage;
mod wire;
