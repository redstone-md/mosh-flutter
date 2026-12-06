use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, OnceLock};

use super::types::{DeviceLinkError, DeviceLinkErrorKind, Result};
use crate::account_id::AccountId;
use crate::inbox::{self, Inbox};
use crate::moss_ffi::{MossNode, MossReceivedMessage};
use crate::shared_node::SharedMossNode;

pub const LINK_CHANNEL: &str = "mosh-device-link";
pub(crate) const LINK_STREAM_ID: u32 = 3;
static INBOX: OnceLock<Inbox> = OnceLock::new();

pub(crate) struct LinkTransport {
    carrier: Carrier,
    requested: HashSet<AccountId>,
    rooms: BTreeSet<String>,
    #[cfg(test)]
    pub(crate) sent_packets: Vec<Vec<u8>>,
}

enum Carrier {
    Moss {
        shared: Arc<SharedMossNode>,
        node: Arc<MossNode>,
    },
    /// Reaches no one and receives nothing: a runtime test reads what was
    /// sent from `sent_packets` and hands packets to the runtime itself.
    #[cfg(test)]
    Offline { account: AccountId },
}

impl LinkTransport {
    pub fn new(shared: Arc<SharedMossNode>) -> Result<Self> {
        INBOX.get_or_init(|| inbox::register(|channel| channel == LINK_CHANNEL));
        let node = shared.acquire(0, None).map_err(|_| unavailable())?;
        // Own devices' room frames carry where each runs.
        if node.set_message_callback().is_err()
            || node.register_stream_handler(LINK_STREAM_ID).is_err()
        {
            shared.release();
            return Err(unavailable());
        }
        Ok(Self::carried_by(Carrier::Moss { shared, node }))
    }

    /// A transport for runtime tests that touches no Moss node, so those
    /// tests share no process-global network state and run in parallel.
    #[cfg(test)]
    pub(crate) fn offline(account: &str) -> Self {
        Self::carried_by(Carrier::Offline {
            account: account.into(),
        })
    }

    fn carried_by(carrier: Carrier) -> Self {
        Self {
            carrier,
            requested: HashSet::new(),
            rooms: BTreeSet::new(),
            #[cfg(test)]
            sent_packets: Vec::new(),
        }
    }

    /// This installation's account.
    pub fn account(&self) -> Result<AccountId> {
        match &self.carrier {
            Carrier::Moss { node, .. } => Ok(node.account()),
            #[cfg(test)]
            Carrier::Offline { account } => Ok(account.clone()),
        }
    }

    /// Keeps this device in exactly the `wanted` rooms ([`super::rooms`]).
    /// A room that fails to open or to close is tried again next call.
    pub fn set_rooms(&mut self, wanted: BTreeSet<String>) {
        let node = match &self.carrier {
            Carrier::Moss { node, .. } => node,
            #[cfg(test)]
            Carrier::Offline { .. } => {
                self.rooms = wanted;
                return;
            }
        };
        let held = std::mem::take(&mut self.rooms);
        self.rooms = held
            .union(&wanted)
            .filter(
                |room| match (held.contains(*room), wanted.contains(*room)) {
                    (true, true) => true,
                    (false, true) => {
                        let joined = node.join_room(room).is_ok();
                        if joined {
                            node.announce_in(room);
                        }
                        joined
                    }
                    (true, false) => node.leave_room(room).is_err(),
                    (false, false) => false,
                },
            )
            .cloned()
            .collect();
    }

    pub fn send(&mut self, peer: &AccountId, packet: &[u8]) -> Result<()> {
        #[cfg(test)]
        self.sent_packets.push(packet.to_vec());
        let node = match &self.carrier {
            Carrier::Moss { node, .. } => node,
            #[cfg(test)]
            Carrier::Offline { .. } => return Ok(()),
        };
        // An own device's node is known only once it announced it.
        let route = &node.node_of(peer).ok_or_else(disconnected)?;
        if !self.requested.contains(peer) {
            // Moss retains this target and retries its handshake itself.
            node.connect_to_peer(route).map_err(|_| disconnected())?;
            self.requested.insert(peer.clone());
        }
        // SendStream starts its reader itself. OpenStream would perform a
        // blocking overlay lookup while the runtime holds the service lock;
        // the retained connect request and protocol retries own discovery.
        node.send_stream(route, LINK_STREAM_ID, packet)
            .map_err(|_| disconnected())
    }

    pub fn drain(&self) -> Vec<MossReceivedMessage> {
        match &self.carrier {
            Carrier::Moss { node, .. } => {
                // OnStream starts readers for peers connected since registration.
                // Moss's periodic reader refresh otherwise waits up to 30 seconds.
                let _ = node.register_stream_handler(LINK_STREAM_ID);
                INBOX.get().map(Inbox::drain).unwrap_or_default()
            }
            #[cfg(test)]
            Carrier::Offline { .. } => Vec::new(),
        }
    }
}

fn unavailable() -> DeviceLinkError {
    DeviceLinkError::new(DeviceLinkErrorKind::Unavailable)
}
fn disconnected() -> DeviceLinkError {
    DeviceLinkError::new(DeviceLinkErrorKind::ConnectionLost)
}

impl Drop for LinkTransport {
    fn drop(&mut self) {
        self.set_rooms(BTreeSet::new());
        match &self.carrier {
            Carrier::Moss { shared, .. } => shared.release(),
            #[cfg(test)]
            Carrier::Offline { .. } => {}
        }
    }
}
