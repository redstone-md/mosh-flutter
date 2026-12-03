//! Waking the owner's phones for a message request (ADR 0056, "Waking an
//! owner phone"). The opener asks Dart for a request wake while no owner
//! device has acknowledged its request, on a backoff; the owner's devices
//! hand Dart the secret their phones join the link's handle with, and the
//! handles of replaced addresses the service must rotate onto it.
use super::*;
use crate::contact_address::{OutgoingRequest, OwnerWakes, WakeRotation};
use crate::conversation::wake::{Wake, WakePurpose};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

/// An owner device that is online answers well within this after the
/// opener joins the route, so its phones are not woken for nothing.
const FIRST_WAKE_MS: u64 = 15_000;

impl Guest {
    /// Whether to wake the owner's phones now: 15 s into this stay on the
    /// route, then on the request's own `backoff`, which outlives the stay.
    /// A wake sends every frame again at once, so the phone it wakes has
    /// them within seconds.
    fn wake_due(&mut self, now: u64, backoff: &mut OwnerWakes) -> bool {
        let from = *self.wakes_from.get_or_insert(now + FIRST_WAKE_MS);
        if now < from || !backoff.due(now) {
            return false;
        }
        self.repeats = Repeats::default();
        true
    }
}

impl PrivateDmRuntime {
    /// Queues a request wake for every outgoing request no owner device
    /// acknowledged yet, when its link names a handle and this build has a
    /// wake service, as its stay on the route says ([`Guest::wake_due`]).
    pub(super) fn wake_owners(&mut self, now: u64) {
        let Some(service) = self.wake.service.clone() else {
            return;
        };
        let Some(waiting) = self
            .contact
            .opened()
            .map(|book| book.sent.unacknowledged().cloned().collect::<Vec<_>>())
        else {
            return;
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
            if !guest.wake_due(now, &mut request.owner_wakes) {
                continue;
            }
            self.contact.request_wakes.push(Wake {
                service: service.clone(),
                handle: URL_SAFE_NO_PAD.encode(handle),
                purpose: WakePurpose::Request,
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
    pub(in crate::private_dm_runtime) fn take_request_wakes(&mut self) -> Vec<Wake> {
        std::mem::take(&mut self.contact.request_wakes)
    }

    /// The secret this device's phone joins the link's request handle
    /// with; none before the address exists here, an error while the
    /// address book cannot be read.
    pub fn contact_request_wake_secret(&mut self) -> Result<Option<String>, ContactAddressError> {
        Ok(self.contact_book()?.address.wake_secret())
    }

    /// The request wake handles of replaced addresses to rotate onto the
    /// current address's at the wake service.
    pub fn contact_wake_rotations(&mut self) -> Result<Vec<WakeRotation>, ContactAddressError> {
        Ok(self.contact_book()?.wake_rotations(now_ms()))
    }

    /// The wake service rotated the handle of the request wake secret `from`.
    pub fn contact_wake_rotated(&mut self, from: &str) -> Result<(), ContactAddressError> {
        Ok(self.contact_book()?.address.wake_rotated(from)?)
    }

    /// This address's link as builds before request wakes rendered it.
    #[cfg(test)]
    pub(super) fn contact_link_without_wake(&mut self) -> String {
        let book = self.contact_book().unwrap();
        book.address.link_without_wake().unwrap()
    }
}
