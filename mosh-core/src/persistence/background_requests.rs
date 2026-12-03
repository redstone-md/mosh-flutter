//! Message requests in the background notification ledger (ADR 0056): one
//! alert per incoming request, queued with its first `contact_address` row.
//! The alert carries no sender data, so nothing of the request is read here.
use super::background_delivery::{decode, encode};
use super::*;
use crate::api::conversation::{BridgeConversationKind, BridgeConversationRef};
use serde::{Deserialize, Serialize};

const REQUEST_PREFIX: &str = "request/";
const REQUEST_END: &str = "request0";
pub(super) const REQUEST_ID_PREFIX: &str = "background-request-";

/// The alert for one request, kept under its `contact_address` row's key.
#[derive(Serialize, Deserialize)]
struct RequestAlert {
    id: String,
    request_id: String,
    received_ms: u64,
    acknowledged: bool,
}

/// Every alert has one revision: a request alerts once.
const REVISION: u64 = 1;

impl Persistence {
    /// Saves an incoming request's row under `key`. The first save of a
    /// request queues its alert when Mosh is off screen, in the same
    /// transaction; later saves, its texts and repeats, queue nothing. A
    /// save of an accepted request drops its alert, shown or not.
    pub(crate) fn put_incoming_contact_request(
        &self,
        key: &str,
        request_id: &str,
        record: &[u8],
        undecided: bool,
    ) -> Result<(), PersistenceError> {
        let blob = encrypt_blob(&self.dek, record)?;
        let queued = self.write(|tx| {
            let new = tx
                .open_table(CONTACT_ADDRESS)
                .map_err(db_error)?
                .get(key)
                .map_err(db_error)?
                .is_none();
            if !undecided {
                Self::forget_request_alert(tx, key)?;
            }
            let queued = new && undecided && self.queue_request_alert(tx, key, request_id)?;
            Self::update_row(tx, CONTACT_ADDRESS, key, Some(&blob))?;
            Ok(queued)
        })?;
        if queued {
            crate::api::background::background_delivery_changed();
        }
        Ok(())
    }

    fn queue_request_alert(
        &self,
        tx: &redb::WriteTransaction,
        row: &str,
        request_id: &str,
    ) -> Result<bool, PersistenceError> {
        if !self.background_off_screen(tx)? {
            return Ok(false);
        }
        let alert = RequestAlert {
            id: format!(
                "{REQUEST_ID_PREFIX}{}",
                hex::encode(rand::random::<[u8; 16]>())
            ),
            request_id: request_id.to_string(),
            received_ms: crate::conversation::now_ms(),
            acknowledged: false,
        };
        let blob = encrypt_blob(&self.dek, &encode(&alert)?)?;
        Self::update_row(
            tx,
            BACKGROUND_DELIVERY,
            &format!("{REQUEST_PREFIX}{row}"),
            Some(&blob),
        )?;
        Ok(true)
    }

    /// Drops the alert of the request whose row `row` goes with it, in the
    /// same transaction, so a decided request never alerts.
    pub(super) fn forget_request_alert(
        tx: &redb::WriteTransaction,
        row: &str,
    ) -> Result<(), PersistenceError> {
        Self::update_row(
            tx,
            BACKGROUND_DELIVERY,
            &format!("{REQUEST_PREFIX}{row}"),
            None,
        )
    }

    /// Unshown alerts of requests still waiting, up to `limit`. A request
    /// deleted, blocked or accepted meanwhile took its alert with its row.
    pub(super) fn pending_request_notifications(
        &self,
        tx: &redb::ReadTransaction,
        limit: usize,
    ) -> Result<Vec<BackgroundNotification>, PersistenceError> {
        let alerts = tx.open_table(BACKGROUND_DELIVERY).map_err(db_error)?;
        let mut pending = Vec::new();
        for row in alerts
            .range(REQUEST_PREFIX..REQUEST_END)
            .map_err(db_error)?
        {
            if pending.len() == limit {
                break;
            }
            let (_, bytes) = row.map_err(db_error)?;
            let alert: RequestAlert = decode(&decrypt_blob(&self.dek, bytes.value())?)?;
            if !alert.acknowledged {
                pending.push(alert.notification());
            }
        }
        Ok(pending)
    }

    pub(super) fn ack_request_notification(
        &self,
        id: &str,
        revision: u64,
    ) -> Result<(), PersistenceError> {
        if revision != REVISION {
            return Ok(());
        }
        self.write(|tx| {
            let mut update = None;
            let rows = tx.open_table(BACKGROUND_DELIVERY).map_err(db_error)?;
            for row in rows.range(REQUEST_PREFIX..REQUEST_END).map_err(db_error)? {
                let (key, bytes) = row.map_err(db_error)?;
                let mut alert: RequestAlert = decode(&decrypt_blob(&self.dek, bytes.value())?)?;
                if alert.id == id {
                    alert.acknowledged = true;
                    let blob = encrypt_blob(&self.dek, &encode(&alert)?)?;
                    update = Some((key.value().to_string(), blob));
                    break;
                }
            }
            drop(rows);
            if let Some((key, blob)) = update {
                Self::update_row(tx, BACKGROUND_DELIVERY, &key, Some(&blob))?;
            }
            Ok(())
        })
    }
}

impl RequestAlert {
    /// Names only the request, which has no chat yet: no sender, no text.
    fn notification(self) -> BackgroundNotification {
        BackgroundNotification {
            id: self.id,
            revision: REVISION,
            target: BridgeConversationRef {
                kind: BridgeConversationKind::Dm,
                id: self.request_id.clone(),
            },
            occurrence_id: self.request_id,
            sent_at_ms: self.received_ms,
            message_count: 1,
            sender: None,
            text: None,
            call: None,
            request: true,
        }
    }
}
