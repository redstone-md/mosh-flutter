//! Contact routes the way Tor carries them: a guest's publish reaches only
//! the route's hosts whose onions it dialled, a host's publish only the
//! guests that dialled it and listen on that channel, and no guest ever
//! receives another guest's frame.
use super::*;
use crate::contact_address::ContactAddressError;
use crate::private_dm_runtime::transport::ContactRoutes;
use ed25519_dalek::SigningKey;
use std::collections::{BTreeSet, HashMap};

/// One side's part in a route: its channels and onions, the one it hosts
/// under or the ones it dialled.
#[derive(Default)]
struct Member {
    channels: BTreeSet<String>,
    onions: BTreeSet<[u8; 32]>,
}

/// Who hosts and who joined one contact route, with their channels.
#[derive(Default)]
pub(super) struct MemoryRoute {
    hosts: HashMap<String, Member>,
    guests: HashMap<String, Member>,
}

impl MemoryRoute {
    /// Who receives `from`'s frame on `channel`, or `None` when `from` takes
    /// no part in the room: a guest's frame reaches the hosts it dialled
    /// that listen on `channel`, a host's the guests that dialled it.
    fn recipients(&self, from: &str, channel: &str) -> Option<Vec<String>> {
        let (me, other_side) = if let Some(host) = self.hosts.get(from) {
            (host, &self.guests)
        } else if let Some(guest) = self.guests.get(from) {
            (guest, &self.hosts)
        } else {
            return None;
        };
        let subscribed = other_side
            .iter()
            .filter(|(_, other)| other.channels.contains(channel))
            .filter(|(_, other)| !me.onions.is_disjoint(&other.onions))
            .map(|(peer, _)| peer.clone());
        Some(subscribed.collect())
    }
}

impl MemoryNet {
    /// The frames `peer` received through contact routes on `channel`.
    pub fn room_frames_received(&self, peer: &str, channel: &str) -> usize {
        self.lock()
            .endpoints
            .get(peer)
            .and_then(|endpoint| endpoint.room_frames.get(channel).copied())
            .unwrap_or_default()
    }

    /// Make `peer`'s transport refuse contact routes, the way a Tor that
    /// cannot start does.
    pub fn refuse_contact_routes(&self, peer: &str) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(peer) {
            endpoint.no_contact_routes = true;
        }
    }

    /// `peer`'s process stopped: it leaves every contact route, and frames
    /// waiting in its inbox are lost, as nothing keeps frames for an
    /// offline installation. A restart with the same identity starts from its own store.
    pub fn take_offline(&self, peer: &str) {
        let mut state = self.lock();
        for members in state.routes.values_mut() {
            members.hosts.remove(peer);
            members.guests.remove(peer);
        }
        if let Some(endpoint) = state.endpoints.get_mut(peer) {
            endpoint.inbox.clear();
        }
    }

    /// Whether `peer` currently hosts or joined `room`.
    pub fn on_contact_route(&self, peer: &str, room: &str) -> bool {
        self.lock().routes.get(room).is_some_and(|members| {
            members.hosts.contains_key(peer) || members.guests.contains_key(peer)
        })
    }
}

impl MemoryTransport {
    fn enter(
        &self,
        room: &str,
        channels: &[String],
        onions: &[[u8; 32]],
        host: bool,
    ) -> Result<(), ContactAddressError> {
        let mut state = self.net.lock();
        if state
            .endpoints
            .get(&self.account)
            .is_some_and(|endpoint| endpoint.no_contact_routes)
        {
            return Err(ContactAddressError::Unavailable);
        }
        let members = state.routes.entry(room.to_string()).or_default();
        let side = if host {
            &mut members.hosts
        } else {
            &mut members.guests
        };
        let member = side.entry(self.account.clone()).or_default();
        member.channels.extend(channels.iter().cloned());
        member.onions.extend(onions.iter().copied());
        if let Some(endpoint) = state.endpoints.get_mut(&self.account) {
            endpoint.started = true;
        }
        Ok(())
    }
}

impl NetState {
    /// Delivers `from`'s frame published on a contact route, or `None`
    /// when `room` is not one `from` takes part in.
    pub(super) fn publish_on_route(
        &mut self,
        from: &str,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Option<Result<(), PublishError>> {
        let targets = self.routes.get(room)?.recipients(from, channel)?;
        let (refused, failed) = self
            .endpoints
            .get_mut(from)
            .map_or((false, false), |endpoint| {
                *endpoint.publishes.entry(channel.to_string()).or_default() += 1;
                (endpoint.refuse_publishes, endpoint.fail_publishes)
            });
        if refused {
            return Some(Err(PublishError::NoPeers("publishes refused".into())));
        }
        if targets.is_empty() {
            return Some(Err(PublishError::NoPeers("no host or guest yet".into())));
        }
        if failed {
            return Some(Err(PublishError::Other("publish failed".into())));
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

impl ContactRoutes for MemoryTransport {
    fn host(
        &self,
        room: &str,
        seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        let onion = SigningKey::from_bytes(seed).verifying_key().to_bytes();
        self.enter(room, channels, &[onion], true)
    }

    fn join(
        &self,
        room: &str,
        hosts: &[[u8; 32]],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        self.enter(room, channels, hosts, false)
    }

    fn leave(&self, room: &str, _channels: &[String]) {
        if let Some(members) = self.net.lock().routes.get_mut(room) {
            members.hosts.remove(&self.account);
            members.guests.remove(&self.account);
        }
    }
}
