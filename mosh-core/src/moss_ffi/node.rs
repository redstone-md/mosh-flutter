//! Node lifecycle and room operations. Publish refusals keep their existing classification.
use super::*;

impl MossNode {
    pub fn subscribe(&self, channel: &str) -> Result<(), MossFfiError> {
        self.call_string("subscribe", self.runtime.subscribe, channel, |r| {
            r.global_subscriptions.insert(channel.to_string());
        })
    }

    pub fn unsubscribe(&self, channel: &str) -> Result<(), MossFfiError> {
        self.call_string("unsubscribe", self.runtime.unsubscribe, channel, |r| {
            r.global_subscriptions.remove(channel);
        })
    }

    pub fn leave_room(&self, mesh_id: &str) -> Result<(), MossFfiError> {
        self.stop_announcing(mesh_id)?;
        self.call_string("leave_room", self.runtime.leave_room, mesh_id, |r| {
            r.rooms.remove(mesh_id);
            r.subscriptions.retain(|(room, _)| room != mesh_id);
            r.discovery.remove(mesh_id);
        })
    }

    pub fn connect(&self, address: &str) -> Result<(), MossFfiError> {
        self.call_string("connect", self.runtime.connect, address, |r| {
            r.addresses.insert(address.to_string());
        })
    }

    pub fn connect_to_peer(&self, peer_id_hex: &str) -> Result<(), MossFfiError> {
        self.call_string(
            "connect_to_peer",
            self.runtime.connect_to_peer,
            peer_id_hex,
            |r| {
                r.peers.insert(peer_id_hex.to_string());
            },
        )
    }

    pub fn start(&self) -> Result<(), MossFfiError> {
        let handle = self.handle()?;
        check_code("start", unsafe { (self.runtime.start)(*handle) })
    }

    /// Whether the node is in `room` on Moss.
    #[cfg(test)]
    pub(crate) fn in_room(&self, room: &str) -> bool {
        self.native
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .registrations
            .rooms
            .contains(room)
    }

    pub fn join_room(&self, mesh_id: &str) -> Result<(), MossFfiError> {
        let room = c_string(mesh_id)?;
        self.register(
            |handle| {
                check_code("join_room", unsafe {
                    (self.runtime.join_room)(handle, room.as_ptr(), std::ptr::null(), 0)
                })
            },
            |r| {
                r.rooms.insert(mesh_id.to_string());
            },
        )
    }

    pub fn publish_room(
        &self,
        mesh_id: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), MossFfiError> {
        #[cfg(test)]
        record_room_publish(mesh_id, channel, payload);
        #[cfg(test)]
        if let Some(outcome) = take_test_publish_outcome(channel) {
            return outcome;
        }

        let mesh_id = c_string(mesh_id)?;
        let channel = c_string(channel)?;
        let handle = self.handle()?;

        let published = check_publish_code(unsafe {
            (self.runtime.publish_room)(
                *handle,
                mesh_id.as_ptr(),
                channel.as_ptr(),
                payload.as_ptr(),
                payload.len() as u32,
            )
        });
        #[cfg(test)]
        let published = tolerate_unmeshed_test_node(published);
        published
    }

    pub fn publish_room_best_effort(
        &self,
        mesh_id: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), MossFfiError> {
        match self.publish_room(mesh_id, channel, payload) {
            Err(error) if error.is_no_peers() => Ok(()),
            other => other,
        }
    }

    pub fn publish(&self, channel: &str, payload: &[u8]) -> Result<(), MossFfiError> {
        #[cfg(test)]
        if let Some(outcome) = take_test_publish_outcome(channel) {
            return outcome;
        }

        let channel = c_string(channel)?;
        let handle = self.handle()?;
        let code = unsafe {
            (self.runtime.publish)(
                *handle,
                channel.as_ptr(),
                payload.as_ptr(),
                payload.len() as u32,
            )
        };

        let published = check_publish_code(code);
        #[cfg(test)]
        let published = tolerate_unmeshed_test_node(published);
        published
    }

    pub fn set_message_callback(&self) -> Result<(), MossFfiError> {
        self.register(
            |handle| {
                check_code("set_callback", unsafe {
                    (self.runtime.set_callback)(handle, Some(on_moss_message))
                })
            },
            |r| r.messages = true,
        )
    }

    pub fn set_event_callback(&self) -> Result<(), MossFfiError> {
        self.register(
            |handle| {
                check_code("set_event_callback", unsafe {
                    (self.runtime.set_event_callback)(handle, Some(on_moss_event))
                })
            },
            |r| r.events = true,
        )
    }

    pub fn subscribe_room(&self, mesh_id: &str, channel: &str) -> Result<(), MossFfiError> {
        self.call_room_channel(
            "subscribe_room",
            self.runtime.subscribe_room,
            mesh_id,
            channel,
            |r| {
                r.subscriptions
                    .insert((mesh_id.to_string(), channel.to_string()));
            },
        )
    }

    pub fn unsubscribe_room(&self, mesh_id: &str, channel: &str) -> Result<(), MossFfiError> {
        self.call_room_channel(
            "unsubscribe_room",
            self.runtime.unsubscribe_room,
            mesh_id,
            channel,
            |r| {
                r.subscriptions
                    .remove(&(mesh_id.to_string(), channel.to_string()));
            },
        )
    }

    fn call_string(
        &self,
        name: &'static str,
        operation: MossSubscribe,
        value: &str,
        update: impl FnOnce(&mut transport_owner::Registrations),
    ) -> Result<(), MossFfiError> {
        let value = c_string(value)?;
        // SAFETY: CString lives through the call and all operations share this ABI.
        self.register(
            |handle| check_code(name, unsafe { operation(handle, value.as_ptr()) }),
            update,
        )
    }

    fn call_room_channel(
        &self,
        name: &'static str,
        operation: MossRoomChannel,
        mesh_id: &str,
        channel: &str,
        update: impl FnOnce(&mut transport_owner::Registrations),
    ) -> Result<(), MossFfiError> {
        let mesh_id = c_string(mesh_id)?;
        let channel = c_string(channel)?;
        // SAFETY: both CString arguments remain valid through the native call.
        self.register(
            |handle| {
                check_code(name, unsafe {
                    operation(handle, mesh_id.as_ptr(), channel.as_ptr())
                })
            },
            update,
        )
    }
}

impl Drop for MossNode {
    fn drop(&mut self) {
        let state = self
            .native
            .get_mut()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(handle) = state.handle.take() {
            // SAFETY: exclusive ownership; all read leases and Arcs have ended.
            unsafe {
                (self.runtime.stop)(handle);
            }
        }
    }
}
