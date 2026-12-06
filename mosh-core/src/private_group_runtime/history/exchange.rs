//! Only discovery is room-scoped; replies use the shared bounded directed owner.
use super::*;
use super::{
    protocol::{DirectedHistory, GroupBody},
    records::GroupRecord,
};
use crate::conversation::recovery::{
    transport,
    wire::{HistoryFrame, HistoryMessage, HistoryPull},
};
impl GroupSession {
    pub(super) fn pull_history(&mut self, now: u64) -> Result<(), PrivateGroupError> {
        let checkpoint = &self.recovery.checkpoint;
        let Some(source) = checkpoint.source.clone() else {
            return Ok(());
        };
        self.send_history(
            Some(source),
            HistoryMessage::Pull(HistoryPull {
                manifest: checkpoint.progress.manifest.clone().unwrap_or_default(),
                offset: checkpoint.progress.cursor,
                fragment_offset: checkpoint.partial.as_ref().map_or(0, |p| p.offset()),
                deletion_digest: checkpoint.deletion_digest.clone(),
                journal: !checkpoint.journal_complete,
                journal_after: checkpoint.journal_after.clone(),
            }),
        )?;
        self.recovery.last_pull = now;
        Ok(())
    }

    pub(super) fn send_history(
        &mut self,
        recipient: Option<String>,
        message: HistoryMessage<GroupRecord>,
    ) -> Result<(), PrivateGroupError> {
        let permit = self.history_dispatch.permit();
        self.reply_history(
            recipient,
            self.recovery.checkpoint.progress.request_id.clone(),
            self.recovery.checkpoint.round,
            message,
            permit,
        )
    }

    pub(super) fn reply_history(
        &mut self,
        recipient: Option<String>,
        request_id: String,
        round: u64,
        message: HistoryMessage<GroupRecord>,
        permit: transport::DispatchPermit,
    ) -> Result<(), PrivateGroupError> {
        let scope = self.own_history_scope()?;
        let partial_digest = matches!(&message, HistoryMessage::Pull(pull) if !pull.journal)
            .then(|| {
                self.recovery
                    .checkpoint
                    .partial
                    .as_ref()
                    .map(|partial| partial.digest().to_string())
            })
            .flatten();
        self.dispatch_history_body(
            recipient,
            request_id,
            round,
            GroupBody {
                scope,
                message,
                evidence: None,
                partial_digest,
                erased_fragment: false,
            },
            permit,
        )
    }

    pub(super) fn dispatch_history_body(
        &mut self,
        recipient: Option<String>,
        request_id: String,
        round: u64,
        body: GroupBody,
        permit: transport::DispatchPermit,
    ) -> Result<(), PrivateGroupError> {
        let envelope = self.history_envelope(recipient.clone(), request_id, round, &body)?;
        if let Some(recipient) = recipient {
            let proof = self.sign_application(&envelope, &self.control_channel)?;
            let bytes = serde_json::to_vec(&DirectedHistory {
                group_id: self.group_id.clone(),
                proof,
            })
            .map_err(|e| PrivateGroupError::Codec(e.to_string()))?;
            if self.rooms.tor_only(&self.mesh_id) {
                return self.send_history_over_tor(recipient.into(), &bytes, permit);
            }
            transport::enqueue(self.node.clone(), recipient.into(), bytes, permit)
                .map_err(PrivateGroupError::Codec)
        } else {
            self.publish_control(&envelope)
        }
    }

    /// A reply in a group that hides the node goes to the recipient's onion
    /// only, even when the recipient is a trusted contact (ADR 0059).
    fn send_history_over_tor(
        &self,
        recipient: AccountId,
        bytes: &[u8],
        permit: transport::DispatchPermit,
    ) -> Result<(), PrivateGroupError> {
        let Some(member) = self.member_with_account(&recipient) else {
            return Ok(());
        };
        // Not complete, so the route can never judge it trusted: Tor only.
        let members = crate::private_dm_runtime::RoomMembers {
            complete: false,
            ..crate::private_dm_runtime::RoomMembers::each([member])
        };
        let channel = super::super::history_channel(&self.group_id);
        let sent = transport::hand_over(permit, || {
            self.rooms
                .send_to_members(&self.mesh_id, &members, &channel, bytes)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = sent {
            dlog::write_repeating(
                LogLevel::Info,
                kinds::FRAME,
                &self.group_id,
                &format!("group history over tor deferred: {error}"),
            );
        }
        Ok(())
    }

    /// One history body sealed by this device for `recipient`, or for the
    /// whole room without one.
    pub(super) fn history_envelope(
        &self,
        recipient: Option<String>,
        request_id: String,
        round: u64,
        body: &GroupBody,
    ) -> Result<ControlEnvelope, PrivateGroupError> {
        let mut frame = HistoryFrame {
            version: 1,
            conversation: self.deletions.context.clone(),
            mesh_id: self.mesh_id.clone(),
            channel: self.control_channel.clone(),
            sender_key: String::new(),
            recipient_key: recipient,
            request_id,
            round,
            payload_b64: String::new(),
            signature: String::new(),
        };
        frame
            .seal_payload(self.node.account_signer(), body)
            .map_err(PrivateGroupError::Codec)?;
        Ok(ControlEnvelope::History {
            group_id: self.group_id.clone(),
            frame,
        })
    }
}
