//! Frame routing, peer authentication and handshake liveness.

use super::*;

impl PrivateDmSession {
    pub(super) fn handle_moss_message(
        &mut self,
        message: MossReceivedMessage,
    ) -> Result<(), PrivateDmRuntimeError> {
        if self.has_seen_message(&message)
            || self.published.contains(&message.channel, &message.payload)
        {
            return Ok(());
        }
        self.crypto.enable_dm_forward_recovery();
        if message.channel == self.control_channel {
            self.handle_control(message.payload)
        } else if message.channel == self.data_channel {
            self.handle_data(message.payload)
        } else if message.channel == self.blob_channel {
            self.handle_blob(message.payload)
        } else {
            Ok(())
        }
    }

    pub(super) fn has_seen_message(&mut self, message: &MossReceivedMessage) -> bool {
        // Control frames are exempt. The handshake's entire recovery mechanism
        // is re-sending the identical KeyPackage until the peer answers, and
        // this dedup keys on the payload hash — so every retransmission after
        // the first was dropped here, before handle_control ever saw it. The
        // re-answer path written precisely for a lost Welcome was therefore
        // unreachable, and a session whose first Welcome went missing hung on
        // "waiting" forever. Measured on a live pair: 85 KeyPackages published,
        // exactly one delivered, zero re-answers.
        //
        // Safe because every control branch is idempotent — each checks
        // `peer_joined` before acting. Data frames still dedup: those are what
        // would otherwise double up in the message history.
        //
        // Blob frames are exempt for the same reason as control. A receiver
        // that never got chunk 7 asks for chunk 7 again, and that request is
        // byte-identical to the one before it, so the sender dropped every
        // repeat here and never re-served — one lost chunk hung the transfer
        // for good. Users saw exactly that at 63%, 32% and 0%. Re-served chunk
        // frames are byte-identical too, so they need the same exemption.
        // Idempotent on both sides: serve_chunks just re-encrypts, and
        // ingest_chunk answers Duplicate for a chunk already held. What stops
        // the repeats from becoming a flood is the in-flight window in
        // next_chunk_request, not this set.
        if message.channel == self.control_channel
            || message.channel == self.blob_channel
            || self.devices_live()
        {
            return false;
        }
        self.seen.seen_before(&message.channel, &message.payload)
    }

    /// Remember the peer's display name from an inbound frame's `from_device`.
    pub(super) fn note_peer_name(&mut self, from_device: &str) {
        if from_device.is_empty() || from_device == self.device_id {
            return;
        }
        if self.peer_display_name.as_deref() != Some(from_device) {
            self.peer_display_name = Some(from_device.to_string());
        }
    }

    /// Remember the counterpart's account at admission or from authenticated
    /// conversation traffic. Callers reject cleartext changes after admission.
    pub(super) fn note_peer_account(&mut self, id: Option<AccountId>) {
        if let Some(id) = id {
            if self.peer_account.as_ref() != Some(&id) {
                self.peer_account = Some(id);
                self.record_dirty = true;
            }
        }
    }

    /// The counterpart's handshake frame arrived: the session is no longer
    /// waiting for somebody to show up, and our Hello is due at once.
    pub(super) fn note_handshake_frame(&mut self) {
        self.peer_joined = true;
        self.state = next_state(self.state, SessionEvent::HandshakeFrame);
        self.last_hello_send_ms = 0;
    }

    /// A frame from `from_device` decrypted: [`Self::note_authenticated`]
    /// under the name it carries.
    pub(super) fn note_authenticated_frame(&mut self, from_device: &str) {
        self.note_peer_name(from_device);
        self.note_authenticated();
    }

    /// The counterpart is alive and holds the group: a frame of it
    /// decrypted, or the counterpart's own admission to its epoch arrived.
    /// This is the only way into `Connected`.
    pub(super) fn note_authenticated(&mut self) {
        if self.crypto.is_ready() {
            self.peer_joined = true;
            let before = self.state;
            self.state = next_state(before, SessionEvent::AuthenticatedFrame);
            self.recovery_hello_delay_ms = None;
            self.authenticated_since_tick = true;
            // Only the change into Connected is news. Written on every frame,
            // the line read like a reconnect every few seconds.
            if before != DmSessionState::Connected {
                self.settle_room();
                self.wake.own.resend();
                self.resume_exhausted_sends();
                dlog::write(
                    LogLevel::Info,
                    kinds::HANDSHAKE,
                    &self.session_id,
                    &format!("session connected (was {before:?})"),
                );
            }
        }
    }

    /// True when a pending KeyPackage should be re-published: the handshake is
    /// not complete, we still hold the payload, and the throttle window elapsed.
    pub(super) fn handshake_resend_due(&self, now_ms: u64) -> bool {
        !self.peer_joined
            && self.pending_key_package.is_some()
            && now_ms.saturating_sub(self.last_handshake_send_ms) >= HANDSHAKE_RESEND_MS
    }

    /// The single outbound chokepoint for control/data/blob frames. A Data
    /// frame is the user's message and carries a delivery status, so a
    /// refusal has to reach the caller. Control and Blob frames repeat on
    /// their own cadence and report nothing, so "no peers yet" is not news
    /// for them; every other failure still comes back.
    pub(super) fn route_send(
        &self,
        kind: ChannelKind,
        payload: &[u8],
    ) -> Result<(), PrivateDmRuntimeError> {
        // Refused before anything is saved for it.
        ensure_fits(payload)?;
        self.saved()?.publish(kind, payload)
    }

    /// Saves what a frame must not leave ahead of: the ratchet that sealed
    /// it, so a restart cannot seal another frame with the same key, and
    /// every write of the step so far, so what the frame tells a peer is on
    /// disk before the peer hears it. Frames sealed one after another leave
    /// after one save, and a frame that sealed nothing since the last save
    /// writes nothing. A joiner that still waits for its Welcome has sealed
    /// nothing and saves no record, whether or not its device identity gave
    /// it a membership already: a record without an MLS group can never be
    /// restored.
    pub(super) fn saved(&self) -> Result<Saved<'_>, PrivateDmRuntimeError> {
        self.describe_counterpart();
        if self.devices_live() {
            self.device_frames_may_leave()?;
        }
        if let Some(store) = &self.store {
            if self.record_is_final() {
                let (record, snapshot) = self.transition()?;
                store.keep_dm_transition(&self.session_id, &record, &snapshot)?;
            }
            store.sync()?;
        }
        Ok(Saved(self))
    }
}

/// A session whose sealed frames may leave. It is borrowed until they have,
/// so nothing is sealed in between.
pub(super) struct Saved<'a>(&'a PrivateDmSession);

impl Saved<'_> {
    pub(super) fn publish(
        &self,
        kind: ChannelKind,
        payload: &[u8],
    ) -> Result<(), PrivateDmRuntimeError> {
        ensure_fits(payload)?;
        let session = self.0;
        let channel = kind.channel_for(&session.session_id);
        if session.devices_live() {
            return session.send_device_frame(&channel, payload);
        }
        // Device-enabled sessions can bootstrap over the same directed carrier.
        if let Some(peer) = session.peer_account.as_ref().filter(|peer| {
            session.membership.is_some() && session.transport.reach(peer) != PeerTransport::None
        }) {
            if let Some(frame) = crate::stream_transport::frame_for_channel(&channel, payload) {
                if session.transport.send_to_peer_frame(peer, &frame).is_ok() {
                    return Ok(());
                }
            }
        }
        match session
            .transport
            .publish(&session.mesh_id, &channel, payload)
        {
            Ok(()) => Ok(()),
            Err(PublishError::NoPeers(_)) if kind != ChannelKind::Data => Ok(()),
            Err(error) => Err(PrivateDmRuntimeError::Moss(error.to_string())),
        }
    }
}

fn ensure_fits(payload: &[u8]) -> Result<(), PrivateDmRuntimeError> {
    if payload.len() > crate::conversation::MAX_PUBLISH_BYTES {
        return Err(PrivateDmRuntimeError::PayloadTooLarge);
    }
    Ok(())
}

impl PrivateDmSession {
    /// Hand the counterpart's account to the transport as an explicit connect
    /// target. The substrate is room-blind, so organic discovery only reaches
    /// the counterpart by chance; the explicit target is dialed immediately
    /// and retried by moss's maintenance loop until connected (direct first,
    /// then its own relay). One call per id value: moss keeps the
    /// registration, and a peer that re-handshakes under a fresh identity
    /// re-registers on the id change. Driven by the same ~1s drain tick as
    /// pump_handshake.
    pub(super) fn pump_peer_connect(&mut self) {
        self.describe_counterpart();
        self.connect_devices();
        self.connect_counterpart();
        self.refresh_room_discovery();
    }

    fn connect_counterpart(&mut self) {
        let Some(id) = self.peer_account.clone() else {
            return;
        };
        if self.connect_requested_for.as_ref() == Some(&id) {
            return;
        }
        match self.transport.connect_peer(&id) {
            Ok(()) => {
                dlog::write(
                    LogLevel::Info,
                    kinds::CONNECT,
                    &self.session_id,
                    &format!("connect_peer requested for {id}"),
                );
                self.connect_requested_for = Some(id);
                self.last_connect_outcome = Some(ConnectOutcome::Requested);
            }
            // Leave connect_requested_for unset so the next tick retries the
            // registration itself (e.g. node not started yet during rehydrate).
            // Every tick retries, so the line is written once per window.
            Err(error) => {
                dlog::write_repeating(
                    LogLevel::Error,
                    kinds::CONNECT,
                    id.as_str(),
                    &format!("connect_peer failed: {error}"),
                );
                self.last_connect_outcome = Some(ConnectOutcome::Failed);
            }
        }
    }

    /// How the counterpart is reachable right now, or `None` before its id is
    /// known.
    pub(super) fn reach(&self) -> PeerTransport {
        self.reach_by(|id| self.transport.reach(id))
    }

    /// The same answer read from one mesh report, so every peer in it is
    /// judged against the same moment.
    pub(super) fn reach_in(&self, info: &MeshInfo) -> PeerTransport {
        self.reach_by(|id| self.transport.reach_in(id, info))
    }

    pub(super) fn reach_by(&self, reach: impl Fn(&AccountId) -> PeerTransport) -> PeerTransport {
        if let Some(best) = self.peer_device_reach(&reach) {
            return best;
        }
        self.peer_account
            .as_ref()
            .map_or(PeerTransport::None, reach)
    }

    /// Best-effort retransmit of the joiner's KeyPackage while the MLS handshake
    /// is still incomplete. Driven by the inbound drain loop (≈1/s), throttled
    /// to HANDSHAKE_RESEND_MS. Once the peer has joined the pending payload is
    /// dropped so nothing is re-sent.
    pub(super) fn pump_handshake(&mut self, now_ms: u64) {
        if self.peer_joined {
            self.pending_key_package = None;
            return;
        }
        if !self.handshake_resend_due(now_ms) {
            return;
        }
        let Some(payload) = self.pending_key_package.clone() else {
            return;
        };
        self.last_handshake_send_ms = now_ms;
        let _ = self.route_send(ChannelKind::Control, &payload);
    }

    /// Initial negotiation retries quickly; a saved/lost peer backs off.
    /// Authenticated traffic restores the existing connected keepalive cadence.
    /// Replies remain throttled so two sides cannot ping-pong indefinitely.
    pub(super) fn pump_hello(&mut self, now_ms: u64) {
        let answer = std::mem::take(&mut self.hello_answer_due);
        if !self.can_encrypt_for_peer() {
            return;
        }
        let since_send = now_ms.saturating_sub(self.last_hello_send_ms);
        let due = if self.state == DmSessionState::Connected {
            let quiet = now_ms.saturating_sub(self.last_authenticated_rx_ms) >= KEEPALIVE_MS;
            quiet && since_send >= KEEPALIVE_MS
        } else {
            since_send >= self.recovery_hello_delay_ms.unwrap_or(HANDSHAKE_RESEND_MS)
        };
        if due || (answer && since_send >= HANDSHAKE_RESEND_MS) {
            self.send_hello(now_ms);
        }
    }

    /// A usable path or user action should not wait for an idle retry deadline.
    pub(super) fn wake_presence_retry(&mut self) {
        if self.recovery_hello_delay_ms.is_some() {
            self.recovery_hello_delay_ms = Some(HANDSHAKE_RESEND_MS);
            self.last_hello_send_ms = 0;
        }
    }

    /// Our side of the handshake is done and there is a group to encrypt
    /// for.
    pub(super) fn can_encrypt_for_peer(&self) -> bool {
        self.peer_joined && self.crypto.is_ready()
    }

    /// One Hello: our account, MLS-encrypted so only the counterpart can read
    /// it and nobody else can forge it. Loss is fine, the pump repeats it.
    pub(super) fn send_hello(&mut self, now_ms: u64) {
        let Some(account) = self.transport.local_account() else {
            return;
        };
        let Ok(ciphertext) = self.crypto.encrypt(account.as_str().as_bytes()) else {
            return;
        };
        let envelope = ControlEnvelope::Hello {
            session_id: self.session_id.clone(),
            participant_id: self.participant_id.clone(),
            from_device: self.device_id.clone(),
            hello_ciphertext_b64: encode(&ciphertext),
        };
        let Ok(payload) = serde_json::to_vec(&envelope) else {
            return;
        };
        if self.last_hello_send_ms != 0 {
            if let Some(delay) = self.recovery_hello_delay_ms.as_mut() {
                *delay = delay.saturating_mul(2).min(IDLE_HELLO_MAX_MS);
            }
        }
        self.last_hello_send_ms = now_ms;
        let _ = self.route_send(ChannelKind::Control, &payload);
    }

    /// Tell a joined counterpart our account while we do not know theirs.
    /// The counterpart answers with an encrypted Hello, which authenticates
    /// its address. Announcements stop once that address is known.
    pub(super) fn pump_peer_announce(&mut self, now_ms: u64) {
        if !self.peer_joined || self.peer_account.is_some() {
            return;
        }
        if now_ms.saturating_sub(self.last_peer_announce_ms) < PEER_ANNOUNCE_RESEND_MS {
            return;
        }
        self.last_peer_announce_ms = now_ms;
        if let Err(error) = self.publish_peer_announce() {
            dlog::write_repeating(
                LogLevel::Error,
                kinds::ANNOUNCE,
                &self.session_id,
                &format!("peer announce failed: {error}"),
            );
        }
    }

    pub(super) fn publish_peer_announce(&self) -> Result<(), PrivateDmRuntimeError> {
        let Some(account) = self.transport.local_account() else {
            return Ok(());
        };
        let envelope = ControlEnvelope::PeerAnnounce {
            session_id: self.session_id.clone(),
            participant_id: self.participant_id.clone(),
            from_device: self.device_id.clone(),
            account,
        };
        let payload = serde_json::to_vec(&envelope)
            .map_err(|error| PrivateDmRuntimeError::Codec(error.to_string()))?;
        self.route_send(ChannelKind::Control, &payload)
    }
}
