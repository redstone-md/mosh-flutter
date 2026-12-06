//! DM admission and the durable dequeue used by commands and background ticks.
use super::*;

impl PrivateDmRuntime {
    /// Admits a text to durable history, then queues it for the shared dequeue.
    /// A refused admission stays Failed. Accepted queued attempts retry when
    /// storage and transport allow publication.
    pub fn send_message(
        &mut self,
        session_id: &str,
        body: String,
    ) -> Result<SendMessageResult, PrivateDmRuntimeError> {
        if !crate::conversation::text_fits(&body) {
            return Err(PrivateDmRuntimeError::BodyTooLarge);
        }
        self.drain_inbound();
        let _step = self.step();
        let message_id = self.session_mut(session_id)?.file_text(body)?;
        self.admit_queued(session_id, &message_id)?;
        if let Err(error) = self.deliver_queued(session_id, now_ms()) {
            dlog::write(
                LogLevel::Error,
                kinds::PERSIST,
                session_id,
                &error.to_string(),
            );
        }
        let result = self.send_result(session_id, &message_id)?;
        if let Err(error) = self.sessions.persist_tail() {
            self.log_persistence_failure(session_id, &error);
        }
        Ok(result)
    }

    /// Puts a failed message back in the queue. A message that is already
    /// waiting its turn is left alone and reported as it stands. Retry admits
    /// a text again, so one an older build filed over the limit is refused;
    /// what that build already sent still resends, as received DMs take any
    /// length.
    pub fn retry_message(
        &mut self,
        session_id: &str,
        message_id: &str,
    ) -> Result<SendMessageResult, PrivateDmRuntimeError> {
        self.drain_inbound();
        let _step = self.step();
        {
            let session = self.session_mut(session_id)?;
            let attempt = session
                .outbound_attempts
                .get(message_id)
                .ok_or_else(|| PrivateDmRuntimeError::MissingMessage(message_id.to_string()))?;
            if matches!(
                attempt.delivery_status,
                MessageDeliveryStatus::Queued | MessageDeliveryStatus::Pending
            ) {
                return self.send_result(session_id, message_id);
            }
            if !crate::conversation::text_fits(&session.queued_body(message_id)?) {
                return Err(PrivateDmRuntimeError::BodyTooLarge);
            }
            session.outbox().reopen(message_id)?;
        }
        self.admit_queued(session_id, message_id)?;
        if let Err(error) = self.deliver_queued(session_id, now_ms()) {
            dlog::write(
                LogLevel::Error,
                kinds::PERSIST,
                session_id,
                &error.to_string(),
            );
        }
        self.send_result(session_id, message_id)
    }

    /// Pending is provisional admission, so even an uncertain refused commit
    /// cannot restore an automatically publishable attempt on the next launch.
    fn admit_queued(
        &mut self,
        session_id: &str,
        message_id: &str,
    ) -> Result<(), PrivateDmRuntimeError> {
        if let Err(error) = self.sessions.persist_admission(session_id, message_id) {
            self.session_mut(session_id)?.outbox().settle(
                message_id,
                Err(error.to_string()),
                OnSent::Retain,
            )?;
            if let Err(save_error) = self.sessions.persist_send(session_id, message_id, true) {
                self.log_persistence_failure(session_id, &save_error);
            }
            return Err(error.into());
        }
        self.session_mut(session_id)?
            .outbox()
            .activate_queue(message_id)?;
        if let Err(error) = self.sessions.persist_send(session_id, message_id, true) {
            self.log_persistence_failure(session_id, &error);
        }
        let session = self.session_mut(session_id)?;
        session.wake_presence_retry();
        session.pump_hello(now_ms());
        Ok(())
    }

    /// Give one session's outbox a turn at `now`, and write down whatever it
    /// settled.
    pub(super) fn deliver_queued(
        &mut self,
        session_id: &str,
        now: u64,
    ) -> Result<(), PrivateDmRuntimeError> {
        let Some(session) = self.sessions.get(session_id) else {
            return Ok(());
        };
        if !session.can_encrypt_for_peer()
            || !session.device_outbox_ready()
            || session.queue_waits()
        {
            return Ok(());
        }
        let queued = queued_in_order(&session.outbound_attempts);
        for message_id in queued {
            self.sessions.persist_send(session_id, &message_id, true)?;
            if let Err(error) = self.session_mut(session_id)?.publish_queued(&message_id) {
                // No retry can shrink a text: fail it once, and let the texts
                // behind it go instead of re-encrypting it on every tick.
                if matches!(error, PrivateDmRuntimeError::PayloadTooLarge) {
                    self.session_mut(session_id)?.outbox().settle(
                        &message_id,
                        Err(error.to_string()),
                        OnSent::Retain,
                    )?;
                    self.sessions.persist_send(session_id, &message_id, true)?;
                    continue;
                }
                self.session_mut(session_id)?
                    .hold_queue(&message_id, &error, now);
                break;
            }
            self.session_mut(session_id)?.queue_failure = None;
            if let Err(error) = self.sessions.persist_send(session_id, &message_id, true) {
                self.log_persistence_failure(session_id, &error);
                break;
            }
        }
        Ok(())
    }

    /// How one message's send stands, as the app is told.
    fn send_result(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<SendMessageResult, PrivateDmRuntimeError> {
        let session = self.session_ref(session_id)?;
        let attempt = session
            .outbound_attempts
            .get(message_id)
            .ok_or_else(|| PrivateDmRuntimeError::MissingMessage(message_id.to_string()))?;
        Ok(SendMessageResult {
            session_id: session.session_id.clone(),
            state: session.state,
            ciphertext_bytes: attempt.ciphertext_bytes,
            message_id: message_id.to_string(),
            sent_at_ms: attempt.sent_at_ms,
            delivery_status: attempt.delivery_status,
            delivery_error: attempt.delivery_error.clone(),
        })
    }
}

/// When the outbox last failed to send, and whether moss refused the text.
/// Only a refusal parks the queue; a local failure is retried on the next
/// tick.
#[derive(Clone, Copy)]
pub(super) struct QueueFailure {
    at: u64,
    refused: bool,
}

impl PrivateDmSession {
    /// Whether the outbox holds its queue: moss refused it while no path to
    /// the counterpart was known, and since then no path has appeared and
    /// nothing authenticated has arrived. An offline contact so costs one
    /// attempt, not one per tick.
    fn queue_waits(&self) -> bool {
        self.queue_failure.is_some_and(|failure| {
            failure.refused
                && self.logged_reach == PeerTransport::None
                && self.last_authenticated_rx_ms <= failure.at
        })
    }

    /// A text that failed to send stays queued. Only the first failure in a
    /// row is logged; a send ends the row.
    fn hold_queue(&mut self, message_id: &str, error: &PrivateDmRuntimeError, now: u64) {
        let failure = QueueFailure {
            at: now,
            refused: matches!(error, PrivateDmRuntimeError::Moss(_)),
        };
        if self.queue_failure.replace(failure).is_none() {
            dlog::write(
                LogLevel::Warn,
                kinds::OUTBOX,
                &self.session_id,
                &format!("queued message {message_id} stays queued: {error}"),
            );
        }
    }

    fn file_text(&mut self, body: String) -> Result<String, PrivateDmRuntimeError> {
        self.ensure_device_authorized()?;
        let mut message = self.messages.stamp(ChatMessage {
            metadata: None,
            from_device: self.device_id.clone(),
            body,
            message_id: None,
            sent_at_ms: None,
            attachment: None,
            call_event: None,
            delivery_status: None,
            delivery_error: None,
            retryable: None,
            retry_count: None,
            read: None,
        });
        message.metadata = Some(crate::message_deletion::MessageMetadata {
            origin: Some(
                crate::message_deletion::MessageOrigin::sign_mls(
                    &format!("dm:{}", self.session_id),
                    message.message_id.as_deref().unwrap_or_default(),
                    message.body.as_bytes(),
                    &self.crypto,
                    self.deletions.store.as_ref(),
                    self.transport
                        .local_account()
                        .as_ref()
                        .map(AccountId::as_str),
                )
                .map_err(PrivateDmRuntimeError::Codec)?,
            ),
            is_own: Some(true),
            ..Default::default()
        });
        let session_id = self.session_id.clone();
        Ok(self
            .outbox()
            .open(message, session_id, Vec::new(), 0)?
            .message_id)
    }
}

/// The queued messages of one session in the order they were written. The
/// stamp is the order the user typed in; the id breaks a same-millisecond tie
/// the same way on every run.
fn queued_in_order(attempts: &HashMap<String, OutboundAttemptRecord>) -> Vec<String> {
    let mut queued: Vec<(u64, &String)> = attempts
        .iter()
        .filter(|(_, attempt)| attempt.delivery_status == MessageDeliveryStatus::Queued)
        .map(|(id, attempt)| (attempt.sent_at_ms, id))
        .collect();
    queued.sort();
    queued.into_iter().map(|(_, id)| id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_messages_come_out_oldest_first() {
        let attempt =
            |id: &str, sent_at_ms: u64, status: MessageDeliveryStatus| OutboundAttemptRecord {
                ever_published: None,
                conversation_id: "s".to_string(),
                message_id: id.to_string(),
                sent_at_ms,
                ciphertext_bytes: 0,
                message_json: String::new(),
                publish_payload_b64: String::new(),
                delivery_status: status,
                delivery_error: None,
                retry_count: 0,
                auto_resends: 0,
                last_send_ms: 0,
            };
        let attempts: HashMap<String, OutboundAttemptRecord> = [
            ("late", 30, MessageDeliveryStatus::Queued),
            ("early", 10, MessageDeliveryStatus::Queued),
            ("sent", 5, MessageDeliveryStatus::Sent),
            ("middle", 20, MessageDeliveryStatus::Queued),
            ("failed", 1, MessageDeliveryStatus::Failed),
        ]
        .into_iter()
        .map(|(id, at, status)| (id.to_string(), attempt(id, at, status)))
        .collect();

        assert_eq!(queued_in_order(&attempts), vec!["early", "middle", "late"]);
    }
}
