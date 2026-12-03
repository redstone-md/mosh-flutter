//! One undecided request per opener Moss id and address (ADR 0056,
//! "Limits"). A newer request replaces the older one, whether the opener's
//! new frame brought it or a linked device's page did.
use super::*;
use crate::contact_address::IncomingRequest;

impl PrivateDmRuntime {
    /// Replaces `older`, its opener's undecided request on the same address,
    /// with `newer`, as when an opener whose withdrawal never reached this
    /// device, or that sends none, asked again.
    /// The older one goes with its texts and leaves a tombstone, so late
    /// copies of it stay out. Its Accept carries over unless `newer` has
    /// one or a withdrawal cancelled it: the invitation admits only the
    /// opener's Moss id, which the newer request proved too, and is sent to
    /// the new reply key from now on. A withdrawal of the older request that
    /// arrives later still cancels it. Returns the record kept.
    pub(super) fn replace_request(
        &mut self,
        older: &IncomingRequest,
        mut newer: IncomingRequest,
        now: u64,
    ) -> Result<IncomingRequest, ContactAddressError> {
        let older_id = older.intro.request_id;
        let unused = {
            let mut book = self.contact_book()?;
            let unused = match (&newer.accepted, &older.accepted) {
                (None, Some(carried)) if !book.cancelled(carried, now) => {
                    newer.accepted = Some(carried.clone());
                    None
                }
                (kept, Some(other)) if kept.as_ref() != Some(other) => {
                    Some(other.session_id.clone())
                }
                _ => None,
            };
            // The newer record is saved first, so a crash never loses an
            // Accept, and the tombstone before the older one goes, so its
            // late copies stay out. An older record left behind is settled
            // by the service step.
            book.requests.save_incoming(newer.clone())?;
            book.decisions.tombstone_replaced(&older_id, now)?;
            book.requests.remove_incoming(&older_id)?;
            unused
        };
        self.contact.inviting.remove(&older_id);
        if let Some(session_id) = unused {
            self.withdraw_invitation(&session_id)?;
        }
        Ok(newer)
    }

    /// Two devices that each stored one request of an opener, which asked
    /// again while one of them was offline, hold both once they sync. Each
    /// keeps the newer by receive time, then id, which every device judges
    /// alike from the synced records.
    pub(super) fn merge_duplicate_requests(&mut self, now: u64) {
        let replaced: Vec<(IncomingRequest, [u8; 16])> = match self.contact.opened() {
            Some(book) => book.superseded(now),
            None => return,
        };
        for (older, newer_id) in replaced {
            let newer = self
                .contact
                .opened()
                .and_then(|book| book.requests.incoming_request(&newer_id).cloned());
            let Some(newer) = newer else { continue };
            if let Err(error) = self.replace_request(&older, newer, now) {
                dlog::write(
                    LogLevel::Warn,
                    kinds::ROOM,
                    "contact address",
                    &format!("could not replace a request: {error}"),
                );
            }
        }
    }
}
