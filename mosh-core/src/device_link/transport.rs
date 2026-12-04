use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use super::types::{DeviceLinkError, DeviceLinkErrorKind, Result};
use crate::account_id::AccountId;
use crate::inbox::{self, Inbox};
use crate::moss_ffi::{MossNode, MossReceivedMessage};
use crate::private_dm_runtime::transport::moss_route;
use crate::shared_node::SharedMossNode;

pub const LINK_CHANNEL: &str = "mosh-device-link";
pub(crate) const LINK_STREAM_ID: u32 = 3;
static INBOX: OnceLock<Inbox> = OnceLock::new();

pub(crate) struct LinkTransport {
    carrier: Carrier,
    requested: HashSet<AccountId>,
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
        if node.register_stream_handler(LINK_STREAM_ID).is_err() {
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
            #[cfg(test)]
            sent_packets: Vec::new(),
        }
    }

    /// This installation's account.
    pub fn account(&self) -> Result<AccountId> {
        match &self.carrier {
            Carrier::Moss { node, .. } => node
                .public_key_hex()
                .map(|node| moss_route::account_of(&node))
                .ok_or_else(unavailable),
            #[cfg(test)]
            Carrier::Offline { account } => Ok(account.clone()),
        }
    }

    pub fn send(&mut self, peer: &AccountId, packet: &[u8]) -> Result<()> {
        #[cfg(test)]
        self.sent_packets.push(packet.to_vec());
        let node = match &self.carrier {
            Carrier::Moss { node, .. } => node,
            #[cfg(test)]
            Carrier::Offline { .. } => return Ok(()),
        };
        let route = moss_route::node_of(peer);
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
        match &self.carrier {
            Carrier::Moss { shared, .. } => shared.release(),
            #[cfg(test)]
            Carrier::Offline { .. } => {}
        }
    }
}
