//! The account's contact address between its devices (ADR 0056): the same
//! digest, page and saved handshake as the Mosh+ pull (ADR 0047), over the
//! roster-authenticated device metadata channel.
use super::name_pull::pulled_recently;
use super::*;
use crate::contact_address::{lock, shared_book, SharedBook, SyncPage};
use crate::conversation::now_ms;
use crate::device_link::{identity::storage_error, names_wire::NameMessage, roster::invalid};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct ContactSync {
    book: Option<SharedBook>,
    account: String,
    roster: String,
    pub(super) last_pull: Option<Instant>,
    /// The digest each linked device last reported saving.
    digests: HashMap<String, String>,
    /// The page each linked device is asked for, by its request id.
    pending: HashMap<String, ([u8; 16], Option<String>)>,
    /// Both digests when the last pull from each linked device finished.
    /// Devices past the request limits may never match; they pull again
    /// only once either side changed.
    pulled: HashMap<String, (Option<String>, String)>,
}

fn page_request(after: Option<String>) -> ([u8; 16], Option<String>) {
    (rand::random(), after)
}

/// Asks for a page and names the requester's `digest` with it.
fn request_message((request_id, after): &([u8; 16], Option<String>), digest: &str) -> NameMessage {
    NameMessage::ContactRequest {
        after: after.clone(),
        request_id: *request_id,
        digest: Some(digest.to_owned()),
    }
}

impl DeviceLinkRuntime {
    /// Opens the installation's address book and tells it which account it
    /// belongs to and every installation that account has.
    pub(super) fn reload_contact(&mut self) -> Result<()> {
        let account = self.identity.roster().user_id();
        let roster = self.identity.roster().digest()?;
        if self.contact_sync.account != account || self.contact_sync.roster != roster {
            self.contact_sync = ContactSync {
                book: self.contact_sync.book.take(),
                account: account.clone(),
                roster,
                ..Default::default()
            };
        }
        if self.contact_sync.book.is_none() {
            let book = shared_book(self.identity.persistence()).map_err(storage_error)?;
            self.contact_sync.book = Some(book);
        }
        let installations: Vec<String> = self
            .identity
            .roster()
            .devices()?
            .into_iter()
            .map(|device| device.account_id)
            .collect();
        self.contact_book()?
            .bind_account(&account, &installations)
            .map_err(storage_error)
    }

    fn contact_book(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, crate::contact_address::AddressBook>> {
        self.contact_sync
            .book
            .as_ref()
            .map(lock)
            .ok_or_else(invalid)
    }

    /// Asks every linked device whose saved digest differs from this one's
    /// for its rows, from the first page, unless neither changed since the
    /// last pull from it.
    pub(super) fn sync_contact(&mut self) -> Result<()> {
        if self.identity.revoked()? || pulled_recently(self.contact_sync.last_pull, Instant::now())
        {
            return Ok(());
        }
        self.contact_sync.last_pull = Some(Instant::now());
        let digest = self.contact_book()?.sync_digest(now_ms());
        for device in self.identity.roster().devices()? {
            let theirs = self.contact_sync.digests.get(&device.device_id).cloned();
            if device.device_id == self.identity.device().device_id
                || theirs.as_ref() == Some(&digest)
                || self.contact_sync.pulled.get(&device.device_id)
                    == Some(&(theirs, digest.clone()))
            {
                continue;
            }
            let message = request_message(
                self.contact_sync
                    .pending
                    .entry(device.device_id.clone())
                    .or_insert_with(|| page_request(None)),
                &digest,
            );
            self.send_names(&device, message);
        }
        Ok(())
    }

    pub(super) fn receive_contact(
        &mut self,
        sender: &DeviceDescriptor,
        message: NameMessage,
    ) -> Result<()> {
        match message {
            NameMessage::ContactRequest {
                after,
                request_id,
                digest,
            } => {
                if let Some(digest) = digest {
                    self.note_contact_digest(sender, digest);
                }
                let page = self.contact_book()?.export_sync(after.as_deref(), now_ms());
                if after.is_none() {
                    self.send_contact_saved(sender)?;
                }
                self.send_names(sender, NameMessage::ContactBatch { page, request_id });
            }
            NameMessage::ContactBatch { page, request_id }
                if self
                    .contact_sync
                    .pending
                    .get(&sender.device_id)
                    .is_some_and(|(pending, _)| *pending == request_id) =>
            {
                self.receive_contact_page(sender, page)?;
            }
            NameMessage::ContactSaved { digest } => self.note_contact_digest(sender, digest),
            _ => {}
        }
        Ok(())
    }

    fn receive_contact_page(&mut self, sender: &DeviceDescriptor, page: SyncPage) -> Result<()> {
        // A page that cannot be merged is dropped like any invalid packet;
        // the next pull asks again.
        let next = self
            .contact_book()?
            .merge_sync(page, now_ms())
            .map_err(|_| invalid())?;
        match next {
            Some(after) => {
                let page = page_request(Some(after));
                let digest = self.contact_book()?.sync_digest(now_ms());
                let message = request_message(&page, &digest);
                self.contact_sync
                    .pending
                    .insert(sender.device_id.clone(), page);
                self.send_names(sender, message);
            }
            None => {
                self.contact_sync.pending.remove(&sender.device_id);
                let digest = self.send_contact_saved(sender)?;
                let theirs = self.contact_sync.digests.get(&sender.device_id).cloned();
                self.contact_sync
                    .pulled
                    .insert(sender.device_id.clone(), (theirs, digest));
            }
        }
        Ok(())
    }

    /// Keeps the digest `sender` reported saving, if it is one.
    fn note_contact_digest(&mut self, sender: &DeviceDescriptor, digest: String) {
        if digest.len() == 64 {
            self.contact_sync
                .digests
                .insert(sender.device_id.clone(), digest);
        }
    }

    /// Tells `peer` this device's digest and returns it.
    fn send_contact_saved(&mut self, peer: &DeviceDescriptor) -> Result<String> {
        let digest = self.contact_book()?.sync_digest(now_ms());
        self.send_names(
            peer,
            NameMessage::ContactSaved {
                digest: digest.clone(),
            },
        );
        Ok(digest)
    }
}
