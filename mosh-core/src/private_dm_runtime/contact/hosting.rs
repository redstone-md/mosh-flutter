//! The owner's onion routes for its contact address: which it hosts and keeps.

use super::*;
use crate::contact_address::AddressKeys;

impl PrivateDmRuntime {
    /// Hosts the current route and every retired one that still has
    /// undecided requests, and leaves the rest.
    pub(super) fn keep_hosting(&mut self, now: u64) {
        if self.contact.unavailable || now < self.contact.host_retry_ms {
            return;
        }
        if let Err(error) = self.host_routes() {
            self.contact.host_retry_ms = now + HOST_RETRY_MS;
            dlog::write(
                LogLevel::Warn,
                kinds::ROOM,
                "contact address",
                &format!("could not host: {error}"),
            );
        }
    }

    pub(super) fn host_routes(&mut self) -> Result<(), ContactAddressError> {
        let (installation, wanted) = self.wanted_routes()?;
        let stale: Vec<(String, String)> = self
            .contact
            .hosted
            .iter()
            .filter(|(room, _)| !wanted.contains_key(*room))
            .map(|(room, channel)| (room.clone(), channel.clone()))
            .collect();
        let fresh: Vec<AddressKeys> = wanted
            .into_iter()
            .filter(|(room, _)| !self.contact.hosted.contains_key(room))
            .map(|(_, keys)| keys)
            .collect();
        if stale.is_empty() && fresh.is_empty() {
            return Ok(());
        }
        let rooms = self
            .transport
            .contact_routes()
            .ok_or(ContactAddressError::Unavailable)?;
        for (room, channel) in stale {
            rooms.leave(&room, &[channel]);
            self.contact.hosted.remove(&room);
        }
        for keys in fresh {
            let route = keys.route();
            let hosted = rooms.host(
                &route.room(),
                &keys.host_of(&installation).to_bytes(),
                &[route.request_channel()],
            );
            if hosted == Err(ContactAddressError::Unavailable) {
                self.contact.unavailable = true;
            }
            hosted?;
            self.contact
                .hosted
                .insert(route.room(), route.request_channel());
        }
        Ok(())
    }

    /// This installation and the generations it hosts, by route room.
    pub(super) fn wanted_routes(
        &mut self,
    ) -> Result<(String, BTreeMap<String, AddressKeys>), ContactAddressError> {
        let mut book = self.contact_book()?;
        let wanted: BTreeMap<String, AddressKeys> = book
            .hosted_generations()?
            .into_iter()
            .map(|keys| (keys.route().room(), keys))
            .collect();
        let installation = book.installation().to_string();
        if installation.is_empty() && !wanted.is_empty() {
            return Err(failed("this installation has no account yet"));
        }
        Ok((installation, wanted))
    }
}
