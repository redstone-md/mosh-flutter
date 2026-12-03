//! Waking the owner's phones for a message request (ADR 0056, "Waking an
//! owner phone"). The opener asks Dart for a request wake while no owner
//! device has acknowledged its request, on a backoff; the owner's devices
//! hand Dart the secret their phones join the link's handle with, and the
//! secrets of replaced addresses whose handles the service must revoke.
use super::*;
use crate::contact_address::OutgoingRequest;
use crate::conversation::wake::WakeRequest;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

/// An owner device that is online answers well within this, so its phones
/// are not woken for nothing.
const FIRST_WAKE_MS: u64 = 15_000;
/// The wake service lets a request handle be woken once in 2 minutes.
const WAKE_GAP_FIRST_MS: u64 = 2 * 60_000;
const WAKE_GAP_MAX_MS: u64 = 60 * 60_000;

/// When an opener next wakes the owner's phones: 15 s after it joined the
/// route, then after 2 minutes, doubling to an hour.
pub(super) struct OwnerWakes {
    next_ms: Option<u64>,
    gap_ms: u64,
}

impl Default for OwnerWakes {
    fn default() -> Self {
        Self {
            next_ms: None,
            gap_ms: WAKE_GAP_FIRST_MS,
        }
    }
}

impl OwnerWakes {
    /// Whether to wake now; if so, the next time is scheduled.
    fn due(&mut self, now: u64) -> bool {
        let next = *self.next_ms.get_or_insert(now + FIRST_WAKE_MS);
        if now < next {
            return false;
        }
        self.next_ms = Some(now + self.gap_ms);
        self.gap_ms = (self.gap_ms * 2).min(WAKE_GAP_MAX_MS);
        true
    }
}

impl PrivateDmRuntime {
    /// Queues a request wake for every outgoing request no owner device
    /// acknowledged yet, when its link names a handle and this build has a
    /// wake service. A wake also sends the frames again from the start, so
    /// the phone it wakes has them within seconds.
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
        for request in waiting {
            let address = request.address();
            let Some(handle) = address.wake_handle else {
                continue;
            };
            let key = hex::encode(address.address_key);
            let Some(guest) = self.contact.joined.get_mut(&key) else {
                continue;
            };
            if !guest.owner_wakes.due(now) {
                continue;
            }
            guest.repeats = Repeats::default();
            self.contact.request_wakes.push(WakeRequest {
                service: service.clone(),
                handle: URL_SAFE_NO_PAD.encode(handle),
                chat: hex::encode(request.intro.request_id),
                call_id: None,
                preview: None,
                request: true,
            });
        }
    }

    /// The request wakes asked for since the last call.
    pub(in crate::private_dm_runtime) fn take_request_wakes(&mut self) -> Vec<WakeRequest> {
        std::mem::take(&mut self.contact.request_wakes)
    }

    /// The secret this device's phone joins the link's request handle
    /// with; none before the address exists here.
    pub fn contact_request_wake(&mut self) -> Option<String> {
        let book = self.contact_book().ok()?;
        Some(book.address.request_wake()?.secret().to_string())
    }

    /// The request wake secrets of replaced addresses whose handles the
    /// wake service has not revoked yet.
    pub fn contact_wake_revocations(&mut self) -> Vec<String> {
        match self.contact_book() {
            Ok(book) => book
                .address
                .revocations
                .pending()
                .map(str::to_string)
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The wake service revoked the handle of `secret`.
    pub fn contact_wake_revoked(&mut self, secret: &str) -> Result<(), ContactAddressError> {
        Ok(self.contact_book()?.address.revocations.revoked(secret)?)
    }

    /// This address's link as builds before request wakes rendered it.
    #[cfg(test)]
    pub(super) fn contact_link_without_wake(&mut self) -> String {
        let book = self.contact_book().unwrap();
        book.address.link_without_wake().unwrap()
    }
}
