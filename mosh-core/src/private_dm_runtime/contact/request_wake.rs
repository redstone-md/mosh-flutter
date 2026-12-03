//! Waking the owner's phones for a message request (ADR 0056, "Waking an
//! owner phone"). The opener asks Dart for a request wake while no owner
//! device has acknowledged its request, on a backoff; the owner's devices
//! hand Dart the secret their phones join the link's handle with, and the
//! secrets of replaced addresses whose handles the service must revoke.
use super::*;
use crate::contact_address::{OutgoingRequest, OwnerWakes};
use crate::conversation::wake::{WakeKind, WakeRequest};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

/// An owner device that is online answers well within this after the
/// opener joins the route, so its phones are not woken for nothing.
const FIRST_WAKE_MS: u64 = 15_000;
/// The wake service lets a request handle be woken once in 2 minutes.
const WAKE_GAP_FIRST_MS: u64 = 2 * 60_000;
const WAKE_GAP_MAX_MS: u64 = 60 * 60_000;

/// The backoff after a wake at `now`: the next one after the gap, which
/// doubles from 2 minutes to an hour.
fn woken(now: u64, last: Option<OwnerWakes>) -> OwnerWakes {
    let gap_ms = last.map_or(WAKE_GAP_FIRST_MS, |last| last.gap_ms);
    OwnerWakes {
        next_ms: now + gap_ms,
        gap_ms: (gap_ms * 2).min(WAKE_GAP_MAX_MS),
    }
}

impl PrivateDmRuntime {
    /// Queues a request wake for every outgoing request no owner device
    /// acknowledged yet, when its link names a handle and this build has a
    /// wake service: 15 s after the opener joined the route, then on the
    /// request's own backoff, kept across restarts. A wake also sends the
    /// frames again from the start, so the phone it wakes has them within
    /// seconds.
    pub(super) fn wake_owners(&mut self, now: u64) {
        let Some(service) = self.wake.service.clone() else {
            return;
        };
        let waiting: Vec<OutgoingRequest> = match self.contact.opened() {
            Some(book) => book
                .sent
                .outgoing()
                .filter(|request| request.acked.is_empty() && request.chat.is_none())
                .cloned()
                .collect(),
            None => return,
        };
        for mut request in waiting {
            let address = request.address();
            let Some(handle) = address.wake_handle else {
                continue;
            };
            let Some(guest) = self
                .contact
                .joined
                .get_mut(&hex::encode(address.address_key))
            else {
                continue;
            };
            let from = *guest.wakes_from.get_or_insert(now + FIRST_WAKE_MS);
            let next = request.owner_wakes.map_or(0, |wakes| wakes.next_ms);
            if now < from.max(next) {
                continue;
            }
            guest.repeats = Repeats::default();
            request.owner_wakes = Some(woken(now, request.owner_wakes));
            self.contact.request_wakes.push(WakeRequest {
                service: service.clone(),
                handle: URL_SAFE_NO_PAD.encode(handle),
                chat: hex::encode(request.intro.request_id),
                kind: WakeKind::Request,
                call_id: None,
                preview: None,
            });
            self.save_owner_wakes(request);
        }
    }

    /// Keeps `request`'s new backoff; one that is lost wakes again sooner.
    fn save_owner_wakes(&mut self, request: OutgoingRequest) {
        let saved = self
            .contact_book()
            .and_then(|mut book| Ok(book.sent.save_outgoing(request)?));
        if let Err(error) = saved {
            dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                "contact address",
                &format!("could not keep a request's wake backoff: {error}"),
            );
        }
    }

    /// The request wakes asked for since the last call.
    pub(in crate::private_dm_runtime) fn take_request_wakes(&mut self) -> Vec<WakeRequest> {
        std::mem::take(&mut self.contact.request_wakes)
    }

    /// The secret this device's phone joins the link's request handle
    /// with; none before the address exists here, an error while the
    /// address book cannot be read.
    pub fn contact_request_wake_secret(&mut self) -> Result<Option<String>, ContactAddressError> {
        Ok(self.contact_book()?.address.wake_secret())
    }

    /// The request wake secrets of replaced addresses whose handles the
    /// wake service has not revoked yet.
    pub fn contact_wake_revocations(&mut self) -> Vec<String> {
        match self.contact_book() {
            Ok(book) => book
                .address
                .generations
                .unrevoked()
                .map(str::to_string)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The wake service revoked the handle of `secret`.
    pub fn contact_wake_revoked(&mut self, secret: &str) -> Result<(), ContactAddressError> {
        Ok(self.contact_book()?.address.generations.revoked(secret)?)
    }

    /// This address's link as builds before request wakes rendered it.
    #[cfg(test)]
    pub(super) fn contact_link_without_wake(&mut self) -> String {
        let book = self.contact_book().unwrap();
        book.address.link_without_wake().unwrap()
    }
}
