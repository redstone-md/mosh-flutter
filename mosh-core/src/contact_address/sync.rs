//! The account's address and owner decisions between linked devices
//! (ADR 0056, "The address belongs to the account"), pulled page by page
//! over device metadata as Mosh+ is (ADR 0047).
//!
//! A merge only adds facts. It never closes an invitation or removes a
//! request: the DM runtime does that in its service step, because only it
//! holds the invitations Accept minted.
use super::book::{AddressBook, AddressState};
use super::decisions::{Blocked, Tombstone};
use super::generations::{address_of, Retired};
use super::limits::admits_text;
use super::records::IncomingRequest;
use crate::persistence::PersistenceError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;

/// A page stays well below the device-metadata packet limit.
const PAGE_BYTES: usize = 16 * 1024;
/// The texts of one request travel in chunks of about this size.
const CHUNK_BYTES: usize = 8 * 1024;
const PAGE_ITEMS: usize = 64;

/// One page of the account's address rows, in key order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SyncPage {
    items: Vec<Keyed>,
    next: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Keyed {
    key: String,
    item: SyncItem,
}

/// The keys order requests before the secrets that answer them, and the
/// address state last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SyncItem {
    Admitted {
        request_id: String,
        session_id: String,
    },
    Blocked {
        moss_id: String,
        blocked: Blocked,
    },
    Past {
        address: String,
    },
    Request(IncomingRequest),
    Tombstone {
        request_id: String,
        tombstone: Tombstone,
    },
    Retired(Retired),
    State(AddressState),
}

impl AddressBook {
    /// The page after `after`. Pages fill up to 16 KiB; a single item too
    /// large for a page is left out rather than stalling the pull.
    pub fn export_sync(&self, after: Option<&str>, now: u64) -> SyncPage {
        let mut items = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        for keyed in self.sync_items(now) {
            if after.is_some_and(|after| keyed.key.as_str() <= after) {
                continue;
            }
            let size = serde_json::to_vec(&keyed).map_or(usize::MAX, |json| json.len());
            if size > PAGE_BYTES {
                continue;
            }
            if bytes + size > PAGE_BYTES || items.len() == PAGE_ITEMS {
                next = items.last().map(|last: &Keyed| last.key.clone());
                break;
            }
            bytes += size;
            items.push(keyed);
        }
        SyncPage { items, next }
    }

    /// What linked devices compare before they pull: equal digests mean
    /// equal rows.
    pub fn sync_digest(&self, now: u64) -> String {
        let mut hash = Sha256::new();
        for keyed in self.sync_items(now) {
            hash.update(serde_json::to_vec(&keyed).unwrap_or_default());
        }
        hex::encode(hash.finalize())
    }

    /// Takes a linked device's page and returns where the next one starts.
    /// The last page means that device has answered.
    pub fn merge_sync(&mut self, page: SyncPage, now: u64) -> Result<Option<String>, String> {
        if page.items.len() > PAGE_ITEMS {
            return Err("contact address page is too long".into());
        }
        for keyed in page.items {
            self.merge_item(keyed.item, now)
                .map_err(|error| error.to_string())?;
        }
        if page.next.is_none() {
            self.heard_from_sibling();
        }
        Ok(page.next)
    }

    fn sync_items(&self, now: u64) -> Vec<Keyed> {
        let mut items: Vec<Keyed> = self
            .requests
            .admitted
            .iter()
            .map(|(id, session)| keyed(format!("a:{id}"), admitted(id, session)))
            .chain(self.blocked().map(|(moss_id, blocked)| {
                keyed(
                    format!("b:{moss_id}"),
                    SyncItem::Blocked {
                        moss_id: moss_id.clone(),
                        blocked: blocked.clone(),
                    },
                )
            }))
            .chain(self.past().map(|address| {
                keyed(
                    format!("p:{address}"),
                    SyncItem::Past {
                        address: address.clone(),
                    },
                )
            }))
            .collect();
        for request in self
            .incoming()
            .filter(|request| !self.settled(request, now))
        {
            items.extend(request_chunks(request));
        }
        items.extend(self.tombstones(now).map(|(id, tombstone)| {
            keyed(
                format!("t:{id}"),
                SyncItem::Tombstone {
                    request_id: id.clone(),
                    tombstone: tombstone.clone(),
                },
            )
        }));
        items.extend(self.retired.iter().map(|(address, retired)| {
            keyed(format!("x:{address}"), SyncItem::Retired(retired.clone()))
        }));
        items.extend(self.state.iter().map(|state| {
            keyed(
                "z".into(),
                SyncItem::State(AddressState {
                    account: String::new(),
                    ..state.clone()
                }),
            )
        }));
        items
    }

    fn merge_item(&mut self, item: SyncItem, now: u64) -> Result<(), PersistenceError> {
        match item {
            SyncItem::Admitted {
                request_id,
                session_id,
            } => self.merge_admitted(&request_id, &session_id),
            SyncItem::Blocked { moss_id, blocked } => self.merge_blocked(&moss_id, blocked),
            SyncItem::Past { address } => self.remember_past(address),
            SyncItem::Request(request) => self.merge_incoming(request, now).map(drop),
            SyncItem::Tombstone {
                request_id,
                tombstone,
            } => self.merge_tombstone(&request_id, tombstone, now),
            SyncItem::Retired(retired) => self.retire(retired),
            SyncItem::State(state) => self.merge_state(state),
        }
    }

    /// The incoming requests still waiting for a decision. A request that
    /// was decided elsewhere stays in the book until the DM runtime settles
    /// it, but is not offered again.
    pub fn undecided(&self, now: u64) -> impl Iterator<Item = &IncomingRequest> {
        self.incoming()
            .filter(move |request| !self.settled(request, now))
    }

    /// Whether a request was decided on some device: it became a chat, was
    /// deleted or its opener blocked. The DM runtime removes it.
    pub fn settled(&self, request: &IncomingRequest, now: u64) -> bool {
        let id = &request.intro.request_id;
        self.admitted(id) || self.deleted(id, now) || self.blocks(&request.intro.opener)
    }

    /// Stores `remote`, a request or part of its texts from a linked device
    /// or the opener, and returns the stored record. Texts are united by id
    /// and the invitation this device minted stays. The intake limits hold
    /// here too, so a sibling cannot store past them: `None` for a decided
    /// request or a new one without room, and a text past the limits is
    /// left out.
    pub(crate) fn merge_incoming(
        &mut self,
        remote: IncomingRequest,
        now: u64,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        if self.settled(&remote, now) {
            return Ok(None);
        }
        let Some(local) = self.incoming_request(&remote.intro.request_id) else {
            if !self.has_room_for(&remote.intro, &remote.address) {
                return Ok(None);
            }
            let request = IncomingRequest {
                texts: Vec::new(),
                ..remote.clone()
            };
            return self.merge_texts(request, remote);
        };
        let local = local.clone();
        self.merge_texts(local, remote)
    }

    fn merge_texts(
        &mut self,
        local: IncomingRequest,
        remote: IncomingRequest,
    ) -> Result<Option<IncomingRequest>, PersistenceError> {
        let mut merged = local.clone();
        for text in remote.texts {
            let held = merged.texts.iter().any(|t| t.message_id == text.message_id);
            if !held && admits_text(&merged.texts, &text) {
                merged.texts.push(text);
            }
        }
        merged.received_ms = merged.received_ms.min(remote.received_ms);
        merged.accepted = merged.accepted.or(remote.accepted);
        if merged != local || self.incoming_request(&merged.intro.request_id).is_none() {
            self.save_incoming(merged.clone())?;
        }
        Ok(Some(merged))
    }

    fn merge_admitted(
        &mut self,
        request_id: &str,
        session_id: &str,
    ) -> Result<(), PersistenceError> {
        let Some(id) = hex::decode(request_id)
            .ok()
            .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
        else {
            return Ok(());
        };
        if self.admitted(&id) {
            return Ok(());
        }
        self.record_admitted(&id, session_id)
    }

    /// Takes a linked device's address when it ranks higher (ADR 0056): the
    /// higher generation, the smaller secret hash, the higher name revision,
    /// then the smaller name hash.
    fn merge_state(&mut self, remote: AddressState) -> Result<(), PersistenceError> {
        if remote.name.is_empty() || remote.name.len() > 128 {
            return Ok(());
        }
        if self
            .state
            .as_ref()
            .is_some_and(|local| rank(local) >= rank(&remote))
        {
            // The losing address was this account's too.
            return self.remember(address_of(&remote.secret));
        }
        let account = self.siblings.account().to_string();
        self.replace_state(AddressState { account, ..remote })
    }
}

impl AddressBook {
    /// Takes a past address a linked device names; anything but the hex of
    /// a 32-byte key is ignored.
    fn remember_past(&mut self, address: String) -> Result<(), PersistenceError> {
        match hex::decode(&address) {
            Ok(key) if key.len() == 32 => self.remember(address),
            _ => Ok(()),
        }
    }
}

fn rank(state: &AddressState) -> (u64, Reverse<[u8; 32]>, u64, Reverse<[u8; 32]>) {
    (
        state.generation,
        Reverse(Sha256::digest(state.secret).into()),
        state.name_revision,
        Reverse(Sha256::digest(state.name.as_bytes()).into()),
    )
}

fn keyed(key: String, item: SyncItem) -> Keyed {
    Keyed { key, item }
}

fn admitted(id: &str, session: &str) -> SyncItem {
    SyncItem::Admitted {
        request_id: id.to_string(),
        session_id: session.to_string(),
    }
}

/// A request split so each part carries about 8 KiB of its texts as sent.
/// One text within the limits is at most 12 KB as JSON, so every part of a
/// request the limits admit fits a page.
fn request_chunks(request: &IncomingRequest) -> Vec<Keyed> {
    let mut chunks = Vec::new();
    let mut chunk = Vec::new();
    let mut bytes = 0;
    for text in &request.texts {
        let size = serde_json::to_vec(text).map_or(usize::MAX, |json| json.len());
        if bytes + size > CHUNK_BYTES && !chunk.is_empty() {
            chunks.push(std::mem::take(&mut chunk));
            bytes = 0;
        }
        bytes += size;
        chunk.push(text.clone());
    }
    chunks.push(chunk);
    let id = hex::encode(request.intro.request_id);
    chunks
        .into_iter()
        .enumerate()
        .map(|(index, texts)| {
            keyed(
                format!("r:{id}:{index:04}"),
                SyncItem::Request(IncomingRequest {
                    texts,
                    ..request.clone()
                }),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
