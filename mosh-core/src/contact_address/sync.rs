//! The account's address and owner decisions between linked devices
//! (ADR 0056, "The address belongs to the account"), pulled page by page
//! over device metadata as Mosh+ is (ADR 0047).
//!
//! A merge only adds facts. It never closes an invitation or removes a
//! request: the DM runtime does that in its service step, because only it
//! holds the invitations Accept minted.
use super::address::AddressState;
use super::book::AddressBook;
use super::choices::Choice;
use super::decisions::{Blocked, Tombstone};
use super::generations::{address_of, Retired};
use super::records::IncomingRequest;
use crate::account_id::AccountId;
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
        #[serde(rename = "moss_id")]
        opener: AccountId,
        blocked: Blocked,
    },
    /// Whether a chat is trusted with the direct path (ADR 0058).
    Trust {
        session_id: String,
        choice: Choice,
    },
    /// The "always anonymous" switch (ADR 0058).
    AlwaysAnonymous(Choice),
    Past {
        address: String,
    },
    // Boxed: a request with its texts dwarfs every other item.
    Request(Box<IncomingRequest>),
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
        for keyed in sync_items(self, now) {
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
        for keyed in sync_items(self, now) {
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
            merge_item(self, keyed.item, now).map_err(|error| error.to_string())?;
        }
        if page.next.is_none() {
            self.heard_from_sibling();
        }
        Ok(page.next)
    }
}

fn merge_item(book: &mut AddressBook, item: SyncItem, now: u64) -> Result<(), PersistenceError> {
    let current = book.address.current();
    let requests = &book.requests;
    match item {
        SyncItem::Admitted {
            request_id,
            session_id,
        } => match request_id_of(&request_id) {
            Some(id) if !book.requests.admitted(&id) => {
                book.requests.record_admitted(&id, &session_id)
            }
            _ => Ok(()),
        },
        SyncItem::Blocked { opener, blocked } => book.decisions.merge_blocked(&opener, blocked),
        SyncItem::Trust { session_id, choice } => book.choices.merge_trust(&session_id, choice),
        SyncItem::AlwaysAnonymous(choice) => book.choices.merge_always(choice),
        SyncItem::Past { address } if is_address(&address) => book
            .address
            .generations
            .remember(address, current.as_deref()),
        SyncItem::Past { .. } => Ok(()),
        SyncItem::Request(request) => book.merge_incoming(*request, now).map(drop),
        SyncItem::Tombstone {
            request_id,
            tombstone,
        } => book.decisions.merge_tombstone(&request_id, tombstone, now),
        SyncItem::Retired(retired) => {
            book.address
                .generations
                .retire(retired, current.as_deref(), |address| {
                    requests.has_requests(address)
                })
        }
        SyncItem::State(state) => merge_state(book, state),
    }
}

/// Takes a linked device's address when it ranks higher (ADR 0056): the
/// higher generation, the smaller secret hash, the higher name revision,
/// then the smaller name hash. A losing address was the account's too.
fn merge_state(book: &mut AddressBook, remote: AddressState) -> Result<(), PersistenceError> {
    if remote.name.is_empty() || remote.name.len() > 128 {
        return Ok(());
    }
    if let Some(local) = book
        .address
        .state
        .as_ref()
        .filter(|local| rank(local) >= rank(&remote))
    {
        let current = address_of(&local.secret);
        let lost = address_of(&remote.secret);
        return book.address.generations.remember(lost, Some(&current));
    }
    let account = book.siblings.account().to_string();
    let requests = &book.requests;
    book.address
        .replace(AddressState { account, ..remote }, |address| {
            requests.has_requests(address)
        })
}

/// Every row linked devices share, in key order: the keys order requests
/// before the secrets that answer them, and the address state last.
fn sync_items(book: &AddressBook, now: u64) -> Vec<Keyed> {
    let mut items: Vec<Keyed> = book
        .requests
        .admitted_chats()
        .map(|(id, session)| keyed(format!("a:{id}"), admitted(id, session)))
        .collect();
    items.extend(book.decisions.blocked().map(|(opener, blocked)| {
        let item = SyncItem::Blocked {
            opener: opener.clone(),
            blocked: blocked.clone(),
        };
        keyed(format!("b:{opener}"), item)
    }));
    items.extend(choice_items(book));
    items.extend(book.address.generations.past().map(|address| {
        let item = SyncItem::Past {
            address: address.clone(),
        };
        keyed(format!("p:{address}"), item)
    }));
    for request in book.undecided(now) {
        items.extend(request_chunks(request));
    }
    items.extend(book.decisions.tombstones(now).map(|(id, tombstone)| {
        let item = SyncItem::Tombstone {
            request_id: id.clone(),
            tombstone: tombstone.clone(),
        };
        keyed(format!("t:{id}"), item)
    }));
    items.extend(
        book.address
            .generations
            .retired()
            .map(|(address, retired)| {
                keyed(format!("x:{address}"), SyncItem::Retired(retired.clone()))
            }),
    );
    items.extend(book.address.state.as_ref().map(|state| {
        let shared = AddressState {
            account: String::new(),
            ..state.clone()
        };
        keyed("z".into(), SyncItem::State(shared))
    }));
    items
}

/// The route choices, keyed `c:` per chat and `o` for the switch.
fn choice_items(book: &AddressBook) -> impl Iterator<Item = Keyed> + '_ {
    let trust = book.choices.trust_rows().map(|(session_id, choice)| {
        let item = SyncItem::Trust {
            session_id: session_id.clone(),
            choice: *choice,
        };
        keyed(format!("c:{session_id}"), item)
    });
    let always = book
        .choices
        .always_row()
        .map(|choice| keyed("o".into(), SyncItem::AlwaysAnonymous(choice)));
    trust.chain(always)
}

fn request_id_of(hex_id: &str) -> Option<[u8; 16]> {
    hex::decode(hex_id)
        .ok()
        .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
}

/// Whether a linked device's past address is the hex of a 32-byte key.
fn is_address(address: &str) -> bool {
    hex::decode(address).is_ok_and(|key| key.len() == 32)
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
                SyncItem::Request(Box::new(IncomingRequest {
                    texts,
                    ..request.clone()
                })),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
