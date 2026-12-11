//! Code shared by every kind of conversation.
//!
//! A DM, an org group and a public channel differ in how they encrypt and
//! where they publish. Everything under this module is the part that does not
//! differ: the attachment slot table, the message log, the seen-key ring, the
//! mesh view a snapshot ends with, the path a message takes on its way out,
//! the DM invitations one member offers another.
//! Each runtime holds these as fields, or calls them, instead of keeping its
//! own copy, so a fix proven in one kind holds for all three. What each kind
//! keeps on disk goes through one store too, with the table names as data,
//! and an attachment's bytes go in and out through one transfer.

pub mod attachments;
pub mod dedup;
pub mod dm_offers;
pub mod history;
pub mod mesh;
pub(crate) mod mesh_log;
pub mod message_log;
pub mod outbound;
pub mod previews;
pub mod read_events;
pub mod read_marks;
pub mod recovery;
pub mod runtime;
#[cfg(test)]
pub mod test_message;
pub mod transfer;
pub mod typing;
pub mod wake;

use message_log::LogError;

/// The pinned Moss node uses its default application-payload ceiling.
pub(crate) const MAX_PUBLISH_BYTES: usize = 65_536;

/// The longest text any conversation kind sends or accepts, in characters
/// (Unicode scalar values). Four bytes a character still leaves every
/// envelope far under [`MAX_PUBLISH_BYTES`].
pub(crate) const MAX_TEXT_CHARS: usize = 4096;

/// Whether `body` is within [`MAX_TEXT_CHARS`]. Sends, received channel and
/// group texts and history validation share it, so what one device keeps
/// another accepts. Received DMs are not held to it: older clients could
/// send longer ones.
pub(crate) fn text_fits(body: &str) -> bool {
    body.chars().count() <= MAX_TEXT_CHARS
}

/// Wall-clock milliseconds. Zero if the system clock is set before the epoch,
/// which only a badly set machine reports.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Base64 for the payload bytes a stored record carries. Every kind writes
/// its outbound payloads and its attachment blobs this way.
pub fn encode(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
}

pub fn decode(encoded: &str) -> Result<Vec<u8>, LogError> {
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        .map_err(|error| LogError::Codec(error.to_string()))
}
