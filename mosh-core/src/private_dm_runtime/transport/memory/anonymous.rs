//! Anonymous rooms the way Moss carries them: a guest's publish reaches the
//! room's hosts, and a host's publish the guests subscribed to that channel.
//! A host gossips what it receives on to its own topic peers, its guests, so
//! a guest that subscribes to a channel other guests publish on hears them:
//! openers subscribe only to their own reply channel.
use super::*;
use crate::contact_address::ContactAddressError;
use crate::org_envelope::{OrgContext, OrgSigned};
use crate::private_dm_runtime::transport::AnonymousRooms;
use std::collections::{BTreeSet, HashMap};

/// Who hosts and who joined one anonymous room, with their channels.
#[derive(Default)]
pub(super) struct MemoryRoom {
    hosts: HashMap<String, BTreeSet<String>>,
    guests: HashMap<String, BTreeSet<String>>,
}

impl MemoryRoom {
    /// Who receives `from`'s frame on `channel`, or `None` when `from` takes
    /// no part in the room. A guest's frame reaches the hosts subscribed to
    /// `channel` and, gossiped on by them, every other guest subscribed to it.
    fn recipients(&self, from: &str, channel: &str) -> Option<Vec<String>> {
        let subscribed = |side: &HashMap<String, BTreeSet<String>>| -> Vec<String> {
            side.iter()
                .filter(|(peer, channels)| *peer != from && channels.contains(channel))
                .map(|(peer, _)| peer.clone())
                .collect()
        };
        if self.hosts.contains_key(from) {
            return Some(subscribed(&self.guests));
        }
        if !self.guests.contains_key(from) {
            return None;
        }
        let mut recipients = subscribed(&self.hosts);
        if !recipients.is_empty() {
            recipients.extend(subscribed(&self.guests));
        }
        Some(recipients)
    }
}

impl MemoryNet {
    /// The frames `peer` received through anonymous rooms on `channel`.
    pub fn room_frames_received(&self, peer: &str, channel: &str) -> usize {
        self.lock()
            .endpoints
            .get(peer)
            .and_then(|endpoint| endpoint.room_frames.get(channel).copied())
            .unwrap_or_default()
    }

    /// Make `peer`'s transport refuse anonymous rooms, the way a Moss build
    /// without them does.
    pub fn refuse_anonymous_rooms(&self, peer: &str) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(peer) {
            endpoint.no_anonymous_rooms = true;
        }
    }

    /// `peer`'s process stopped: it leaves every anonymous room, and frames
    /// waiting in its inbox are lost, as Moss keeps nothing for an offline
    /// node. A restart with the same identity starts from its own store.
    pub fn take_offline(&self, peer: &str) {
        let mut state = self.lock();
        for members in state.anonymous.values_mut() {
            members.hosts.remove(peer);
            members.guests.remove(peer);
        }
        if let Some(endpoint) = state.endpoints.get_mut(peer) {
            endpoint.inbox.clear();
        }
    }

    /// Whether `peer` currently hosts or joined `room`.
    pub fn in_anonymous_room(&self, peer: &str, room: &str) -> bool {
        self.lock().anonymous.get(room).is_some_and(|members| {
            members.hosts.contains_key(peer) || members.guests.contains_key(peer)
        })
    }
}

impl MemoryTransport {
    fn enter(
        &self,
        room: &str,
        channels: &[String],
        host: bool,
    ) -> Result<(), ContactAddressError> {
        let mut state = self.net.lock();
        if state
            .endpoints
            .get(&self.peer_id)
            .is_some_and(|endpoint| endpoint.no_anonymous_rooms)
        {
            return Err(ContactAddressError::Unavailable);
        }
        let members = state.anonymous.entry(room.to_string()).or_default();
        let side = if host {
            &mut members.hosts
        } else {
            &mut members.guests
        };
        side.entry(self.peer_id.clone())
            .or_default()
            .extend(channels.iter().cloned());
        Ok(())
    }
}

impl NetState {
    /// Delivers `from`'s frame published in an anonymous room, or `None`
    /// when `room` is not one `from` takes part in.
    pub(super) fn publish_anonymous(
        &mut self,
        from: &str,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Option<Result<(), PublishError>> {
        let targets = self.anonymous.get(room)?.recipients(from, channel)?;
        let refused = self.endpoints.get_mut(from).is_some_and(|endpoint| {
            *endpoint.publishes.entry(channel.to_string()).or_default() += 1;
            endpoint.refuse_publishes
        });
        if refused {
            return Some(Err(PublishError::NoPeers("publishes refused".into())));
        }
        if targets.is_empty() {
            return Some(Err(PublishError::NoPeers("no host or guest yet".into())));
        }
        for peer in targets {
            if let Some(endpoint) = self.endpoints.get_mut(&peer) {
                *endpoint.room_frames.entry(channel.to_string()).or_default() += 1;
                endpoint.inbox.push(MossReceivedMessage {
                    channel: channel.to_string(),
                    payload: payload.to_vec(),
                });
            }
        }
        Some(Ok(()))
    }
}

impl AnonymousRooms for MemoryTransport {
    fn host(
        &self,
        room: &str,
        _seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        self.enter(room, channels, true)
    }

    fn join(
        &self,
        room: &str,
        _host_public: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        self.enter(room, channels, false)
    }

    fn leave(&self, room: &str, _channels: &[String]) {
        if let Some(members) = self.net.lock().anonymous.get_mut(room) {
            members.hosts.remove(&self.peer_id);
            members.guests.remove(&self.peer_id);
        }
    }

    fn sign_as_installation(
        &self,
        context: &OrgContext,
        payload: &[u8],
    ) -> Result<OrgSigned, String> {
        let identity = self
            .identity
            .as_ref()
            .ok_or("memory endpoint has no identity")?;
        Ok(crate::org_envelope::sign(identity, context, payload))
    }
}
