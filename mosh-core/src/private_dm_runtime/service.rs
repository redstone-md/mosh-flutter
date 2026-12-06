//! Inbound routing, protocol ticks and live-call synchronization.

use super::*;

impl PrivateDmRuntime {
    /// One protocol step with no caller behind it: take in what arrived and
    /// tick every session. The bridge runs it on its own thread, so
    /// handshakes, keepalives, the outbox and re-sends keep going while the
    /// UI is not polling (a hidden window, a throttled timer).
    pub fn service(&mut self) {
        self.drain_inbound();
    }

    /// Take in every frame that arrived, then give each session its tick.
    /// Used by commands that need maintenance and by [`Self::service`].
    pub(super) fn drain_inbound(&mut self) {
        self.drain_inbound_at(now_ms());
    }

    /// [`Self::drain_inbound`] on a given clock: the frames drained here are
    /// stamped with `now` when the tick records the counterpart's proof.
    pub(super) fn drain_inbound_at(&mut self, now: u64) {
        self.receive_inbound_at(now);
        self.tick(now);
    }

    /// Receive membership/control updates without publishing queued messages.
    /// Deletion must persist cancellation before the next outbox tick.
    pub(super) fn receive_inbound(&mut self) {
        self.receive_inbound_at(now_ms());
    }

    /// [`Self::receive_inbound`] on a given clock, which the contact
    /// address limits count on. Each call is one service step for them.
    fn receive_inbound_at(&mut self, now: u64) {
        self.prepare_devices();
        self.start_contact_step();
        for message in self.transport.drain() {
            self.route_frame(message, now);
        }
    }

    /// Hand one frame to the session it names.
    ///
    /// A single bad inbound frame must never abort the drain — otherwise it
    /// would also fail the caller (e.g. send_message drains first). After a
    /// restart the in-memory replay-dedup set is empty, so the mesh
    /// re-delivers already-consumed MLS messages; decrypting those fails with
    /// "secret deleted to preserve forward secrecy". That is expected, so the
    /// frame is dropped and the drain keeps going.
    pub(super) fn route_frame(&mut self, message: MossReceivedMessage, now: u64) {
        if crate::contact_address::is_contact_channel(&message.channel) {
            return self.route_contact_frame(&message, now);
        }
        if message.channel == devices::DEVICE_CHANNEL {
            if let Err(error) = self.receive_device_packet(&message.payload) {
                dlog::write(LogLevel::Warn, kinds::VERIFY, KIND, &error.to_string());
            }
            return;
        }
        if let Some(session_id) = channel_session_id(&message.channel).map(str::to_string) {
            let occupied = self.sessions.values().any(|session| {
                session.session_id != session_id
                    && (session.call.is_some()
                        || !session.call_occupancy.calls(now_ms()).is_empty())
            });
            let Some(session) = self.sessions.get_mut(&session_id) else {
                return;
            };
            session.call_admission_blocked = occupied;
            if session.ensure_device_authorized().is_err() {
                return;
            }
            if let Err(error) = session.handle_moss_message(message) {
                dlog::write(
                    LogLevel::Warn,
                    kinds::FRAME,
                    &session_id,
                    &format!("dropping inbound frame: {error}"),
                );
            }
        }
    }

    /// One heartbeat for every session: reachability, the handshake and hello
    /// repeats, the outbox, the re-sends. Whatever changed an attempt is
    /// written down afterwards, once the mutable borrow is over.
    pub(super) fn tick(&mut self, now: u64) {
        let lost_window = self.lost_window_ms;
        let wake = self.wake.clone();
        let mesh = if self.sessions.values().next().is_some() {
            self.transport.mesh_info()
        } else {
            None
        };
        let mut dirty: Vec<(String, String)> = Vec::new();
        let mut ready = Vec::new();
        for (session_id, session) in self.sessions.iter_mut() {
            if !session.service_protocols(now, lost_window, mesh.as_ref()) {
                continue;
            }
            session.pump_wake(now, &wake, lost_window);
            ready.push(session_id.clone());
            let changed = session
                .pump_unacked_resends(now)
                .into_iter()
                .chain(session.take_dirty_outbound());
            dirty.extend(changed.map(|message_id| (session_id.clone(), message_id)));
        }
        self.run_outboxes(dirty, ready, now);
        self.pump_contacts(now);
        self.pump_devices(now);
        self.reconcile_call_authority();
        self.save_tails();
        self.sync_native_media();
        self.pump_native_media();
    }

    /// Writes down the attempts an inbound frame or a re-send changed, then
    /// gives each ready session's outbox its turn.
    fn run_outboxes(&mut self, dirty: Vec<(String, String)>, ready: Vec<String>, now: u64) {
        let _step = self.step();
        for (session_id, message_id) in dirty {
            if let Err(error) = self.sessions.persist_send(&session_id, &message_id, false) {
                self.log_persistence_failure(&session_id, &error);
            }
        }
        for session_id in ready {
            if let Err(error) = self.deliver_queued(&session_id, now) {
                dlog::write(
                    LogLevel::Error,
                    kinds::PERSIST,
                    &session_id,
                    &error.to_string(),
                );
            }
        }
    }

    /// Saves what every session gained, then sends the receipts of the
    /// texts whose rows that saved.
    fn save_tails(&mut self) {
        let _step = self.step();
        if let Err(error) = self.sessions.persist_tail() {
            self.log_persistence_failure(KIND, &error);
        }
        let due: Vec<String> = self
            .sessions
            .values()
            .filter(|session| !session.acks_due.is_empty())
            .map(|session| session.session_id.clone())
            .filter(|id| self.sessions.tail_saved(id))
            .collect();
        for id in due {
            if let Some(session) = self.sessions.get_mut(&id) {
                session.send_delivery_acks();
            }
        }
    }

    /// A step of this runtime for its store: the writes of a send command,
    /// of an outbox turn or of a tail save reach the disk together. Inside
    /// one a frame leaves only through [`PrivateDmSession::saved`], which
    /// syncs first. The device, deletion and call work of a tick stays
    /// outside and keeps a sync for every write.
    pub(super) fn step(&self) -> Option<crate::persistence::Step> {
        self.sessions.persistence().map(Persistence::step)
    }

    pub(super) fn log_persistence_failure(
        &self,
        id: &str,
        error: &crate::persistence::PersistenceError,
    ) {
        dlog::write(LogLevel::Error, kinds::PERSIST, id, &error.to_string());
    }
}

impl PrivateDmSession {
    /// Refresh admission and run session protocols before the runtime outbox.
    fn service_protocols(&mut self, now: u64, lost_window: u64, mesh: Option<&MeshInfo>) -> bool {
        if self.ensure_device_authorized().is_err() {
            self.refresh_room_discovery();
            return false;
        }
        if let Err(error) = self.apply_deletions() {
            dlog::write(
                LogLevel::Warn,
                kinds::PERSIST,
                &self.session_id,
                &error.to_string(),
            );
            return false;
        }
        self.pump_attachment_requests();
        let _ = self.sync_deletions(now);
        let _ = self.sync_plus(now);
        self.pump_peer_connect();
        self.pump_liveness(now, lost_window);
        self.pump_reach_log(mesh);
        self.pump_handshake(now);
        self.pump_hello(now);
        self.pump_node_address();
        self.pump_room_offer();
        self.pump_peer_announce(now);
        self.pump_call_signaling(now);
        true
    }
}
