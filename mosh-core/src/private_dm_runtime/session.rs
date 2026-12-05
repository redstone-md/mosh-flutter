//! The DM session: construction, restore, and the persist record.

use super::*;

impl PrivateDmSession {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        role: SessionRole,
        device_id: String,
        participant_id: String,
        session_id: String,
        mesh_id: String,
        fingerprint: String,
        invite_uri: Option<String>,
        listen_port: u16,
        static_peer: Option<String>,
        transport: Arc<dyn DmTransport>,
        crypto: MlsSessionCrypto,
        attachment_store: Arc<AttachmentStore>,
    ) -> Self {
        let control_channel = control_channel(&session_id);
        let data_channel = data_channel(&session_id);
        let blob_channel = blob_channel(&session_id);
        Self {
            plus_schedule: Default::default(),
            wake: Default::default(),
            invitation: None,
            deletions: crate::message_deletion::DeletionBook::new(
                format!("dm:{session_id}"),
                DM_HISTORY,
                None,
            ),
            history_last_rx_ms: 0,
            recovery_boot_ms: 0,
            recovery_pull_ms: 0,
            membership: None,
            device_signer: None,
            store: None,
            device_connect_requested: std::collections::HashSet::new(),
            room_discovery_peers: None,
            last_identity_advertisement: None,
            local_claim_signer: Default::default(),
            role,
            state: DmSessionState::Pending,
            last_authenticated_rx_ms: 0,
            authenticated_since_tick: false,
            hello_answer_due: false,
            stream_backoff_until_ms: 0,
            device_id,
            participant_id,
            session_id,
            mesh_id,
            fingerprint,
            peer_account: None,
            route: match role {
                SessionRole::Alice => route::ContactRoute::drawn(),
                SessionRole::Bob => Default::default(),
            },
            address: Default::default(),
            connect_requested_for: None,
            last_connect_outcome: None,
            logged_reach: PeerTransport::None,
            queue_failure: None,
            invite_uri,
            listen_port,
            static_peer,
            peer_display_name: None,
            peer_joined: false,
            transport,
            crypto,
            messages: MessageLog::default(),
            seen: SeenFrames::default(),
            published: SeenFrames::default(),
            control_channel,
            data_channel,
            blob_channel,
            transfer: Transfer::new(attachment_store),
            outbound_attempts: HashMap::new(),
            call: None,
            call_occupancy: Default::default(),
            call_ends: Default::default(),
            call_controls: Default::default(),
            call_admission_blocked: false,
            pending_key_package: None,
            pending_welcome: None,
            last_handshake_send_ms: 0,
            last_peer_announce_ms: 0,
            last_hello_send_ms: 0,
            recovery_hello_delay_ms: None,
            peer_typing_until_ms: None,
            typing_gate: TypingGate::default(),
            peer_read_ids: Vec::new(),
            sent_read_ids: Vec::new(),
            dirty_outbound: Vec::new(),
            acks_due: Vec::new(),
            record_dirty: false,
        }
    }

    /// What a replayed history says about the handshake: the peer's display
    /// name comes back from an inbound message, and a session that had joined
    /// starts over as `Handshaking` — nothing from the counterpart has been
    /// seen since the restart, so it is not Connected until it proves itself.
    pub(super) fn note_restored_history(&mut self) {
        self.peer_display_name = self
            .invitation
            .as_ref()
            .and_then(|invite| invite.peer_name.clone())
            .or_else(|| {
                self.messages
                    .iter()
                    .map(|message| message.from_device.as_str())
                    .find(|name| !name.is_empty() && *name != self.device_id)
                    .map(str::to_string)
            });
        // Bob only ever has a group after the Welcome; Alice has one from the
        // start, so for her only an inbound message proves the handshake ran.
        let handshake_done = self.crypto.is_ready()
            && (matches!(self.role, SessionRole::Bob)
                || self.peer_display_name.is_some()
                || self
                    .invitation
                    .as_ref()
                    .is_some_and(|invite| invite.consumed)
                || self.has_restored_counterpart());
        if handshake_done {
            self.peer_joined = true;
            self.state = DmSessionState::Handshaking;
            self.recovery_hello_delay_ms = Some(HANDSHAKE_RESEND_MS);
        }
    }

    fn has_restored_counterpart(&self) -> bool {
        self.membership
            .as_ref()
            .map_or(self.crypto.member_count() > 1, |membership| {
                membership.has_counterpart(&self.crypto.member_signers())
            })
    }

    /// Builds the persisted record from the live session. `group_id` reflects
    /// the current MLS group, so re-persisting after the joiner processes the
    /// Welcome replaces the empty placeholder written at accept time.
    pub(super) fn to_persisted_record(&self) -> contracts::PersistedSession {
        contracts::PersistedSession {
            invitation: self.invitation.clone(),
            membership: self.membership.clone(),
            role_is_alice: matches!(self.role, SessionRole::Alice),
            display_name: self.device_id.clone(),
            participant_id: self.participant_id.clone(),
            session_id: self.session_id.clone(),
            mesh_id: self.mesh_id.clone(),
            fingerprint: self.fingerprint.clone(),
            invite_uri: self.invite_uri.clone(),
            signer_public: self.crypto.signer_public(),
            group_id: self.crypto.group_id_bytes().unwrap_or_default(),
            listen_port: self.listen_port,
            static_peer: self.static_peer.clone(),
            peer_account: self.peer_account.clone(),
            peer_onion: self.route.peer_onion,
            trusted: self.route.trusted,
            moss_room: self.route.room,
            moss_room_settled: self.route.settled,
            moss_room_offered: self.route.offered,
            // Only ids of our own messages the peer read survive a restart:
            // the ids of the messages WE receipted are re-derivable from the
            // rehydrated history (the counterpart re-asks only when its
            // screen re-renders), and keeping just these keeps the record
            // small.
            read_message_ids: prune_read_ids(&self.peer_read_ids),
            call_controls: self.call_controls.clone(),
            peer_wakes: self.wake.devices.announced.clone(),
            preview_keys: self.wake.own.keys.clone(),
        }
    }

    /// The message log and the attempts in flight, borrowed together for one
    /// step of a send.
    pub(super) fn outbox(&mut self) -> Outbox<'_, ChatMessage> {
        Outbox::new(&mut self.messages, &mut self.outbound_attempts)
    }

    /// Ids whose delivery state changed from inbound frames since the last
    /// drain — the runtime persists these rows.
    pub(super) fn take_dirty_outbound(&mut self) -> Vec<String> {
        std::mem::take(&mut self.dirty_outbound)
    }
}

#[derive(Clone, Copy)]
pub(super) enum SessionRole {
    Alice,
    Bob,
}

impl SessionRole {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            SessionRole::Alice => "alice",
            SessionRole::Bob => "bob",
        }
    }
}
