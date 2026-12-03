//! The opener's stay on an address route: joined while the request to the
//! address or a withdrawal owed there needs its reply channel, and left
//! once none does.
use super::*;
use crate::contact_address::ContactLink;

impl PrivateDmRuntime {
    /// Joins `address`'s route as a guest, listening on every reply channel
    /// it needs; the next repeat sends the frames. A route joined before
    /// without one of those channels is joined again.
    pub(super) fn join_route(&mut self, address: &ContactLink) -> Result<(), ContactAddressError> {
        let channels = self.reply_channels(address);
        let key = hex::encode(address.address_key);
        if let Some(guest) = self.contact.joined.get(&key) {
            if channels
                .iter()
                .all(|channel| guest.channels.contains(channel))
            {
                return Ok(());
            }
        }
        self.leave_route(address);
        let rooms = self
            .transport
            .anonymous_rooms()
            .ok_or(ContactAddressError::Unavailable)?;
        rooms.join(&address.route().room(), &address.host_key, &channels)?;
        self.contact.joined.insert(
            key,
            Guest {
                channels,
                ..Default::default()
            },
        );
        Ok(())
    }

    /// Leaves `address`'s route once nothing there needs it.
    pub(super) fn leave_route_if_idle(&mut self, address: &ContactLink) {
        if self.reply_channels(address).is_empty() {
            self.leave_route(address);
        }
    }

    fn leave_route(&mut self, address: &ContactLink) {
        let Some(guest) = self
            .contact
            .joined
            .remove(&hex::encode(address.address_key))
        else {
            return;
        };
        if let Some(rooms) = self.transport.anonymous_rooms() {
            rooms.leave(&address.route().room(), &guest.channels);
        }
    }

    /// The reply channels `address`'s route is needed for: the request's,
    /// unless it became a chat here, and those of the withdrawals owed
    /// there. The opener publishes on the request channel without
    /// subscribing, so it never receives other openers' sealed frames.
    fn reply_channels(&self, address: &ContactLink) -> Vec<String> {
        let Some(book) = self.contact.opened() else {
            return Vec::new();
        };
        let route = address.route();
        let asking = book
            .sent
            .outgoing_to(&address.address_key)
            .filter(|request| self.joined_chat(request).is_none());
        let withdrawn = book
            .sent
            .withdrawals()
            .map(|withdrawal| &withdrawal.request)
            .filter(|request| request.address().address_key == address.address_key);
        asking
            .into_iter()
            .chain(withdrawn)
            .map(|request| route.reply_channel(&request.intro.request_id))
            .collect()
    }
}
