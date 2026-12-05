//! What a conversation tells its transport about the counterpart, so the
//! route policy can pick the path (MOSH-175).
//!
//! The session never chooses between Moss and Tor. It knows who the
//! counterpart is, where its onion service answers and whether the user
//! trusts it, and describes exactly that before every outbound frame.

use super::*;
use serde::{Deserialize, Serialize};
use transport::{ChatRoom, Counterpart};

/// The facts the route depends on, kept with the session record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ContactRoute {
    /// Pinned at admission: the invitation, the KeyPackage or the Welcome.
    pub peer_onion: Option<OnionAddress>,
    /// The user lets this counterpart have the direct path. Only a contact
    /// added in person starts trusted.
    pub trusted: bool,
    /// The secret the chat's Moss room is named after: drawn by the inviter,
    /// sealed into the Welcome, handed to linked devices with the chat.
    pub room: Option<[u8; 32]>,
    /// The chat connected: it meets only in the secret's room since.
    pub settled: bool,
    /// This device drew the secret for a chat that connected without one
    /// and waits for a member to confirm it (`room_offer.rs`).
    pub offered: bool,
    /// The Hello the last offer went out with. Not persisted.
    #[serde(skip)]
    pub offer_hello_ms: u64,
}

/// The exporter label the Welcome seals the room secret under.
const ROOM_SEAL: &str = "mosh-dm-room-seal-v1";

impl ContactRoute {
    /// An inviter's chat: no onion or trust yet, and a fresh room secret.
    pub(super) fn drawn() -> Self {
        Self {
            room: Some(draw_room()),
            ..Self::default()
        }
    }

    /// The route a session record kept.
    pub(super) fn stored(rec: &contracts::PersistedSession) -> Self {
        Self {
            peer_onion: rec.peer_onion,
            trusted: rec.trusted,
            room: rec.moss_room,
            settled: rec.moss_room_settled,
            offered: rec.moss_room_offered,
            offer_hello_ms: 0,
        }
    }
}

/// A fresh secret to name a chat's Moss room after.
pub(super) fn draw_room() -> [u8; 32] {
    let mut room = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut room);
    room
}

/// The counterpart a stored chat names when its session does not come
/// back: its trust still counts for every chat with the same contact, and
/// it has no room to open.
pub(super) fn stored_counterpart(rec: &contracts::PersistedSession) -> Counterpart {
    Counterpart {
        accounts: counterpart_accounts(rec.peer_account.as_ref(), rec.membership.as_ref()),
        onion: rec.peer_onion,
        trusted: rec.trusted,
        moss: ChatRoom::Off,
    }
}

/// The counterpart's account and those of its linked devices.
fn counterpart_accounts(
    peer: Option<&AccountId>,
    membership: Option<&devices::DeviceMembership>,
) -> Vec<AccountId> {
    let mut accounts: Vec<AccountId> = peer.into_iter().cloned().collect();
    for device in membership
        .map(|m| m.counterpart_accounts())
        .unwrap_or_default()
    {
        if !accounts.contains(&device) {
            accounts.push(device);
        }
    }
    accounts
}

impl PrivateDmSession {
    /// Every account that speaks for the counterpart, its onion and its
    /// trust: the counterpart's linked devices take its route too.
    pub(super) fn counterpart(&self) -> Counterpart {
        Counterpart {
            accounts: counterpart_accounts(self.peer_account.as_ref(), self.membership.as_ref()),
            onion: self.route.peer_onion,
            trusted: self.route.trusted,
            moss: self.chat_room(),
        }
    }

    /// A device still joining the chat hears it from its sibling, so it
    /// waits off Moss; a chat without a secret stays in the invited room.
    fn chat_room(&self) -> ChatRoom {
        if self.membership.as_ref().is_some_and(|m| m.is_joining()) {
            return ChatRoom::Off;
        }
        let secret = (self.route.room)
            .map(|secret| crate::room_secret::RoomKind::Dm.room_name(&hex::encode(secret)));
        match (secret, self.route.settled) {
            (Some(name), true) => ChatRoom::Secret(name),
            (Some(name), false) => ChatRoom::Moving(name),
            // Until a member offers a secret (`room_offer.rs`).
            (None, _) => ChatRoom::Invited,
        }
    }

    /// The room secret sealed for the epoch the Welcome admits the joiner
    /// to, as the Welcome carries it.
    pub(super) fn sealed_room(&self) -> Option<String> {
        let secret = self.route.room?;
        crate::room_secret::seal(&secret, &self.crypto, ROOM_SEAL, self.session_id.as_bytes())
    }

    /// Keeps the room secret a Welcome carried, when it opens for the epoch
    /// it admitted this device to.
    pub(super) fn take_room(&mut self, sealed: Option<&str>) {
        let opened = sealed
            .and_then(|sealed| {
                crate::room_secret::open(
                    sealed,
                    &self.crypto,
                    ROOM_SEAL,
                    self.session_id.as_bytes(),
                )
            })
            .and_then(|secret| <[u8; 32]>::try_from(secret).ok());
        if self.route.room.is_none() && opened.is_some() {
            self.route.room = opened;
            self.record_dirty = true;
        }
    }

    /// The chat connected: from now on it meets in the secret's room only,
    /// when every member holds the secret. An offered one waits for its
    /// confirmation.
    pub(super) fn settle_room(&mut self) {
        if !self.route.settled && self.route.room.is_some() && !self.route.offered {
            self.route.settled = true;
            self.record_dirty = true;
            self.describe_counterpart();
        }
    }

    /// Tells the transport who this room's counterpart is. Cheap, and called
    /// before every outbound frame so the route never lags the facts.
    pub(super) fn describe_counterpart(&self) {
        self.transport
            .note_counterpart(&self.mesh_id, &self.counterpart());
        self.transport
            .note_device_onions(&self.mesh_id, &self.device_onions());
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
    /// The app's runtime: Moss for trusted contacts and own devices, Tor
    /// for everyone else, picked per conversation by the route policy that
    /// groups share (`routes`). `from_shared_node` has no anonymous path and
    /// serves the Moss loopback suites.
    pub fn anonymous(
        shared_node: Arc<SharedMossNode>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Option<Arc<Persistence>>,
        routes: Arc<RoutedDmTransport>,
    ) -> Self {
        Self::on_node(shared_node, routes, attachment_store, persistence)
    }

    /// Moves this installation's node once every chat left the direct path
    /// its route no longer allows (ADR 0059).
    pub fn move_node(&self) {
        self.transport.rotate_address();
    }
}
