//! The moss node a device link speaks for: its peer id is the moss half of
//! this installation's device identity.
use super::super::{Persistence, PrivateDmRuntimeError};
use super::invalid;
use crate::shared_node::SharedMossNode;
use std::sync::Arc;

/// Production runs on the shared moss node; a test runs on an in-memory
/// endpoint.
pub(in crate::private_dm_runtime) trait DeviceNode:
    Send + Sync
{
    /// This installation's moss peer id, starting the node if it is down.
    fn peer_id(&mut self, store: &Persistence) -> Result<String, PrivateDmRuntimeError>;
}

/// The shared moss node, started on first demand and held until the link
/// drops.
pub(in crate::private_dm_runtime) struct MossDeviceNode {
    shared: Arc<SharedMossNode>,
    held: bool,
}

impl MossDeviceNode {
    pub fn new(shared: Arc<SharedMossNode>) -> Self {
        Self {
            shared,
            held: false,
        }
    }
}

impl DeviceNode for MossDeviceNode {
    fn peer_id(&mut self, store: &Persistence) -> Result<String, PrivateDmRuntimeError> {
        if self.shared.current().is_none() {
            if store.get_device_link()?.is_none() {
                return Err(invalid());
            }
            self.shared.acquire(0, None).map_err(|_| invalid())?;
            self.held = true;
        }
        let node = self.shared.current().ok_or_else(invalid)?;
        // Start readers promptly for recently connected device streams.
        node.register_stream_handler(crate::stream_transport::ATTACHMENT_STREAM_ID)
            .map_err(|_| invalid())?;
        node.public_key_hex().ok_or_else(invalid)
    }
}

impl Drop for MossDeviceNode {
    fn drop(&mut self) {
        if self.held {
            self.shared.release();
        }
    }
}
