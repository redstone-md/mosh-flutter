//! The decisions of the chat-name pull between an account's devices, apart
//! from the runtime that sends and stores the pages.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::chat_names::NameRecord;
use crate::device_link::types::DeviceDescriptor;

/// How long a sync round waits before it pulls from the same peers again.
/// The deletion and PLUS pulls keep the same interval.
const PULL_INTERVAL: Duration = Duration::from_secs(2);

/// Whether a sync round at `now` comes too soon after the last pull.
pub(super) fn pulled_recently(last_pull: Option<Instant>, now: Instant) -> bool {
    last_pull.is_some_and(|last| now.saturating_duration_since(last) < PULL_INTERVAL)
}

/// Whether this device still pulls names from `peer`: from every other
/// device until its initial sync completes, then from each device whose last
/// saved digest differs from its own.
pub(super) fn awaits_names_from(
    own: &str,
    peer: &str,
    initial_sync_complete: bool,
    peer_digest: Option<&str>,
    digest: &str,
) -> bool {
    peer != own && (!initial_sync_complete || peer_digest != Some(digest))
}

/// Whether the last page from `sender` completes the initial pull: every
/// other device of the roster has had its last page saved under this roster.
pub(super) fn others_pulled(
    devices: &[DeviceDescriptor],
    own: &str,
    sender: &str,
    initial_pulls: &HashMap<String, String>,
    roster_hash: &str,
) -> bool {
    devices.iter().all(|device| {
        device.device_id == own
            || device.device_id == sender
            || initial_pulls.get(&device.device_id).map(String::as_str) == Some(roster_hash)
    })
}

/// The key the next page starts after, when `records` filled a whole page.
pub(super) fn next_page_after(records: &[NameRecord]) -> Option<String> {
    // `ChatNames::page` returns at most 16 records.
    if records.len() == 16 {
        records.last().map(|record| record.key.clone())
    } else {
        None
    }
}

#[cfg(test)]
#[path = "name_pull_tests.rs"]
mod tests;
