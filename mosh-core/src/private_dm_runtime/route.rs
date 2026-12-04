//! What a conversation tells its transport about the counterpart, so the
//! route policy can pick the path (MOSH-175).
//!
//! The session never chooses between Moss and Tor. It knows who the
//! counterpart is, where its onion service answers and whether the user
//! trusts it, and describes exactly that before every outbound frame.

use super::*;
use serde::{Deserialize, Serialize};
use transport::Counterpart;

/// The facts the route depends on, kept with the session record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ContactRoute {
    /// Pinned at admission: the invitation, the KeyPackage or the Welcome.
    pub peer_onion: Option<OnionAddress>,
    /// The user lets this counterpart have the direct path. Only a contact
    /// added in person starts trusted.
    pub trusted: bool,
}

impl PrivateDmSession {
    /// Every account that speaks for the counterpart, its onion and its
    /// trust: the counterpart's linked devices take its route too.
    fn counterpart(&self) -> Counterpart {
        let mut accounts: Vec<AccountId> = self.peer_account.iter().cloned().collect();
        for device in self.counterpart_device_accounts() {
            if !accounts.contains(&device) {
                accounts.push(device);
            }
        }
        Counterpart {
            accounts,
            onion: self.route.peer_onion,
            trusted: self.route.trusted,
        }
    }

    /// Tells the transport who this room's counterpart is. Cheap, and called
    /// before every outbound frame so the route never lags the facts.
    pub(super) fn describe_counterpart(&self) {
        self.transport
            .note_counterpart(&self.mesh_id, &self.counterpart());
    }

    /// The first onion address the admission carries wins. A later one in
    /// a cleartext handshake frame cannot redirect the conversation.
    pub(super) fn pin_peer_onion(&mut self, onion: Option<OnionAddress>) {
        if self.route.peer_onion.is_none() && onion.is_some() {
            self.route.peer_onion = onion;
            self.record_dirty = true;
        }
    }

    /// Taking trust back moves the node: the contact may have heard where it
    /// ran, over MLS or in the room on Moss, and must not find it there
    /// again (ADR 0059).
    pub(super) fn set_trusted(&mut self, trusted: bool) {
        if self.route.trusted != trusted {
            self.route.trusted = trusted;
            self.record_dirty = true;
            self.describe_counterpart();
            if !trusted {
                self.transport.rotate_address();
            }
        }
    }
}

impl PrivateDmRuntime {
    /// The app's runtime: Moss for trusted contacts and own devices, `tor`
    /// for everyone else, picked per conversation by the route policy.
    /// `from_shared_node` has no anonymous path and serves the Moss loopback
    /// suites.
    pub fn anonymous(
        shared_node: Arc<SharedMossNode>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
        tor: Arc<dyn DmTransport>,
        settings: Arc<AnonymitySettings>,
    ) -> Self {
        let moss = MossDmTransport::new(shared_node.clone());
        let transport = RoutedDmTransport::new(moss, tor, settings);
        Self::on_node(shared_node, transport, attachment_store, persistence)
    }

    /// Trust a contact with the direct path, or take that back. Untrusting
    /// closes the conversation's Moss room; from then on it uses Tor only.
    /// Moves this installation's node once every chat left the direct path
    /// its route no longer allows (ADR 0059).
    pub fn move_node(&self) {
        self.transport.rotate_address();
    }

    pub fn set_contact_trusted(
        &mut self,
        session_id: &str,
        trusted: bool,
    ) -> Result<SessionSnapshot, PrivateDmRuntimeError> {
        let session = self.session_mut(session_id)?;
        session.set_trusted(trusted);
        if let Err(error) = self.sessions.persist_tail() {
            self.log_persistence_failure(session_id, &error);
        }
        self.poll_session(session_id)
    }
}
