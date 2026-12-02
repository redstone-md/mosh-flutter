//! The limits that keep a flood of requests from filling memory, storage and
//! the chat list (ADR 0056, "Limits"). Each device enforces them on what it
//! stores; counters run on the service step's clock.
use super::frames::{RequestIntro, RequestText};
use super::records::{IncomingRequest, Requests};
use crate::persistence::PersistenceError;
use std::collections::BTreeMap;

/// Undecided requests (`pending` and `accepting`) an account keeps. Past it
/// new requests are neither stored nor acknowledged, and nothing is evicted.
pub(crate) const PENDING_MAX: usize = 50;
/// Texts one request may carry before Accept.
pub(crate) const TEXTS_MAX: usize = 10;
/// UTF-8 bytes of one text written before Accept.
pub(crate) const TEXT_BYTES_MAX: usize = 2_000;
/// Bytes of one sealed opener frame; a larger one is dropped unopened.
pub(crate) const FRAME_BYTES_MAX: usize = 4 * 1024;
/// Opener frames opened in one service step; the rest are dropped, so a
/// flood cannot stall the step that serves the owner's chats.
pub(crate) const FRAMES_PER_STEP: usize = 32;

const BUCKET_SIZE: u32 = 5;
const REFILL_MS: u64 = 60_000;

/// Whether `text` may join a request that already carries `written`.
pub(crate) fn admits_text(written: &[RequestText], text: &RequestText) -> bool {
    written.len() < TEXTS_MAX && text.body.len() <= TEXT_BYTES_MAX
}

/// New requests this device stores: a bucket of 5, refilled one a minute.
/// It lives in memory; a restart starts with a full bucket, and the pending
/// cap still bounds what is stored.
pub(crate) struct RequestBucket {
    tokens: u32,
    refilled_ms: Option<u64>,
}

impl Default for RequestBucket {
    fn default() -> Self {
        Self {
            tokens: BUCKET_SIZE,
            refilled_ms: None,
        }
    }
}

impl RequestBucket {
    /// Takes one token at `now`; false when the bucket is empty. A clock
    /// that goes back refills nothing.
    pub fn take(&mut self, now: u64) -> bool {
        let since = *self.refilled_ms.get_or_insert(now);
        let refills = now.saturating_sub(since) / REFILL_MS;
        if refills > 0 {
            self.tokens = (self.tokens as u64 + refills).min(BUCKET_SIZE as u64) as u32;
            self.refilled_ms = Some(since + refills * REFILL_MS);
        }
        if self.tokens == 0 {
            return false;
        }
        self.tokens -= 1;
        true
    }
}

impl Requests {
    /// The undecided request `intro`'s opener already has on `address`.
    /// An opener has one per address: a new request from it replaces this
    /// one.
    pub fn undecided_from(&self, intro: &RequestIntro, address: &str) -> Option<&IncomingRequest> {
        self.incoming().find(|request| {
            request.intro.opener == intro.opener
                && request.address == address
                && !self.admitted(&request.intro.request_id)
        })
    }

    /// Whether a new request from `intro`'s opener may be stored for
    /// `address`: it replaces its opener's undecided request there, or
    /// the account holds fewer than [`PENDING_MAX`].
    pub fn has_room_for(&self, intro: &RequestIntro, address: &str) -> bool {
        let undecided = self
            .incoming()
            .filter(|request| !self.admitted(&request.intro.request_id));
        self.undecided_from(intro, address).is_some() || undecided.count() < PENDING_MAX
    }

    /// Stores `remote` united with the record held for it, within the
    /// limits: `None` for a new request without room, and a text past the
    /// limits is left out.
    pub(super) fn merge(
        &mut self,
        remote: IncomingRequest,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        let local = match self.incoming_request(&remote.intro.request_id) {
            Some(local) => local.clone(),
            None if self.has_room_for(&remote.intro, &remote.address) => IncomingRequest {
                texts: Vec::new(),
                ..remote.clone()
            },
            None => return Ok(None),
        };
        let merged = unite(local, remote);
        if self.incoming_request(&merged.intro.request_id) != Some(&merged) {
            self.save_incoming(merged.clone())?;
        }
        Ok(Some(merged))
    }
}

/// `local` with `remote`'s texts it lacks, as far as the limits admit, the
/// earlier receive time and either side's Accept.
fn unite(local: IncomingRequest, remote: IncomingRequest) -> IncomingRequest {
    let mut merged = local;
    for text in remote.texts {
        let held = merged.texts.iter().any(|t| t.message_id == text.message_id);
        if !held && admits_text(&merged.texts, &text) {
            merged.texts.push(text);
        }
    }
    merged.received_ms = merged.received_ms.min(remote.received_ms);
    merged.accepted = merged.accepted.or(remote.accepted);
    merged
}

/// Of `undecided` requests, those a newer one of the same opener on the
/// same address supersedes, each with the id of the newest: the later
/// receive time wins, then the larger id.
pub(crate) fn superseded<'a>(
    undecided: impl Iterator<Item = &'a IncomingRequest>,
) -> Vec<(IncomingRequest, [u8; 16])> {
    let mut by_opener: BTreeMap<(&str, &str), Vec<&IncomingRequest>> = BTreeMap::new();
    for request in undecided {
        by_opener
            .entry((request.intro.opener.as_str(), request.address.as_str()))
            .or_default()
            .push(request);
    }
    let mut superseded = Vec::new();
    for mut requests in by_opener.into_values() {
        requests.sort_by_key(|request| (request.received_ms, request.intro.request_id));
        let Some(newest) = requests.pop() else {
            continue;
        };
        let newest = newest.intro.request_id;
        superseded.extend(requests.into_iter().map(|older| (older.clone(), newest)));
    }
    superseded
}
