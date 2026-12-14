//! Stable application transport identity around a replaceable native C handle.
//!
//! Read leases cover every FFI operation. Suspension holds the write lease, so
//! Stop cannot race publication/media, and existing session Arcs remain valid.
use super::config::with_bind;
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::RwLockReadGuard;

#[derive(Default)]
pub(super) struct Registrations {
    pub rooms: BTreeSet<String>,
    /// Joined rooms whose members hear where this node runs (ADR 0059).
    pub announced: BTreeSet<String>,
    pub subscriptions: BTreeSet<(String, String)>,
    pub global_subscriptions: BTreeSet<String>,
    pub discovery: BTreeMap<String, Vec<String>>,
    pub addresses: BTreeSet<String>,
    pub peers: BTreeSet<String>,
    pub streams: BTreeSet<u32>,
    pub messages: bool,
    pub events: bool,
    pub packets: bool,
    /// The relay consent last given at runtime; the birth config may predate it.
    pub onion_relay: Option<crate::onion_relay::OnionRelay>,
}

pub(super) struct NativeNode {
    pub handle: Option<MossHandle>,
    pub registrations: Registrations,
    /// When the current handle's node was born, which is when its network
    /// id started.
    pub born_ms: u64,
    /// The interface a later rebind chose, replacing whatever the birth
    /// config named. `Some(None)` routes by the OS table again.
    pub bind: Option<Option<String>>,
}

impl NativeNode {
    pub fn new(handle: MossHandle) -> Self {
        Self {
            handle: Some(handle),
            registrations: Registrations::default(),
            born_ms: crate::conversation::now_ms(),
            bind: None,
        }
    }
}

pub(super) struct HandleLease<'a>(RwLockReadGuard<'a, NativeNode>);

impl Deref for HandleLease<'_> {
    type Target = MossHandle;
    fn deref(&self) -> &Self::Target {
        self.0
            .handle
            .as_ref()
            .expect("validated native handle lease")
    }
}

impl MossNode {
    /// Whether this node still listens on `channel` in `mesh_id`.
    #[cfg(test)]
    pub(crate) fn subscribed_to_room(&self, mesh_id: &str, channel: &str) -> bool {
        let state = self
            .native
            .read()
            .unwrap_or_else(|error| error.into_inner());
        state
            .registrations
            .subscriptions
            .contains(&(mesh_id.to_string(), channel.to_string()))
    }

    pub(super) fn handle(&self) -> Result<HandleLease<'_>, MossFfiError> {
        let state = self
            .native
            .read()
            .unwrap_or_else(|error| error.into_inner());
        state.handle.ok_or(MossFfiError::TransportOffline)?;
        Ok(HandleLease(state))
    }

    pub(super) fn register(
        &self,
        operation: impl FnOnce(MossHandle) -> Result<(), MossFfiError>,
        update: impl FnOnce(&mut Registrations),
    ) -> Result<(), MossFfiError> {
        let mut state = self
            .native
            .write()
            .unwrap_or_else(|error| error.into_inner());
        // A suspended installation can restore/register local room intent;
        // publications still require a live read lease and cannot restart I/O.
        if let Some(handle) = state.handle {
            operation(handle)?;
        }
        update(&mut state.registrations);
        Ok(())
    }

    pub(crate) fn transport_running(&self) -> bool {
        self.native
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .handle
            .is_some()
    }

    /// Only the installation execution owner may call this after admitted work
    /// has drained. It changes transport ownership, never conversation membership.
    pub(crate) fn suspend_transport(&self) -> Result<(), MossFfiError> {
        let mut state = self
            .native
            .write()
            .unwrap_or_else(|error| error.into_inner());
        match state.handle.take() {
            Some(handle) => self.stop_native(handle),
            None => Ok(()),
        }
    }

    pub(crate) fn resume_transport(&self) -> Result<(), MossFfiError> {
        let mut state = self
            .native
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if state.handle.is_some() {
            return Ok(());
        }
        self.replace_native(&mut state)
    }

    /// Gives a running node a new network id, so whoever knew the old one
    /// can no longer find it (ADR 0059). Everything registered on the old
    /// native node moves to the new one under the same exclusive lease, so
    /// no call sees the swap. A suspended node gets its new id on resume.
    /// Nobody can act on a failure, so it is logged: a node that fails to
    /// stop still lost its handle and is replaced.
    pub(crate) fn rotate_network_id(&self) {
        let mut state = self
            .native
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let Some(handle) = state.handle.take() else {
            return;
        };
        let stopped = self.stop_native(handle);
        if let Err(error) = stopped.and(self.replace_native(&mut state)) {
            crate::diagnostics_log::write(
                crate::diagnostics_log::LogLevel::Warn,
                crate::diagnostics_log::kinds::CONNECT,
                "rotate",
                &format!("the node did not move cleanly to a new network id: {error}"),
            );
        }
    }

    /// Names the interface the next native node is born on, or the OS
    /// routing table for `None`. Moss resolves an interface only when a node
    /// is born, so the choice takes effect when the node is next replaced:
    /// by [`Self::rotate_network_id`] if it runs, on resume if it is
    /// suspended.
    pub(crate) fn set_binding(&self, bind: Option<String>) {
        self.native
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .bind = Some(bind);
    }

    fn stop_native(&self, handle: MossHandle) -> Result<(), MossFfiError> {
        // SAFETY: the caller holds the exclusive lease, which has drained all
        // calls using this handle. Moss_Stop releases the handle whatever it
        // answers, so it is not kept for a retry. A node that never started,
        // as one built suspended, is already where this leaves it.
        let code = unsafe { (self.runtime.stop)(handle) };
        if code != MOSS_ERR_NOT_STARTED {
            check_code("stop", code)?;
        }
        Ok(())
    }

    /// Births a native node with a network id of its own and moves every
    /// registration onto it.
    fn replace_native(&self, state: &mut NativeNode) -> Result<(), MossFfiError> {
        let replacement = self.born_on_its_binding(state)?;
        replacement.restore(&state.registrations)?;
        let handle = replacement
            .native
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .handle
            .take();
        state.handle = handle;
        state.born_ms = crate::conversation::now_ms();
        Ok(())
    }

    /// Births the replacement on the binding chosen for it. An adapter can
    /// vanish between the inventory and the bind, and Moss refuses to build
    /// a node on one it cannot resolve; that must cost the binding, never the
    /// node, so the birth is then repeated on default routing. The app-wide
    /// binding is set to what the node really got, since that is what the UI
    /// reports.
    fn born_on_its_binding(&self, state: &mut NativeNode) -> Result<MossNode, MossFfiError> {
        let Some(bind) = state.bind.clone() else {
            return self.runtime.init_node(&self.mesh_id, &self.config_json);
        };
        let config = with_bind(&self.config_json, Some(&bind));
        let born = match self.runtime.init_node(&self.mesh_id, &config) {
            Err(error) if bind.is_some() => {
                log_rebind(&format!("binding refused, using default routing: {error}"));
                state.bind = Some(None);
                self.runtime
                    .init_node(&self.mesh_id, &with_bind(&self.config_json, Some(&None)))
            }
            born => born,
        }?;
        set_bind_interface(state.bind.clone().flatten());
        Ok(born)
    }

    fn restore(&self, registrations: &Registrations) -> Result<(), MossFfiError> {
        if registrations.messages {
            self.set_message_callback()?;
        }
        if registrations.events {
            self.set_event_callback()?;
        }
        if registrations.packets {
            self.set_packet_callback()?;
        }
        for id in &registrations.streams {
            self.register_stream_handler(*id)?;
        }
        // The consent given last goes in before the node starts, so a node
        // born with consent the owner took back never relays.
        if let Some(relay) = registrations.onion_relay {
            self.set_onion_relay(relay)?;
        }
        self.start()?;
        for room in &registrations.rooms {
            self.join_room(room)?;
        }
        for (room, channel) in &registrations.subscriptions {
            self.subscribe_room(room, channel)?;
        }
        for channel in &registrations.global_subscriptions {
            self.subscribe(channel)?;
        }
        for (room, peers) in &registrations.discovery {
            self.set_room_known_peers(room, peers)?;
        }
        for address in &registrations.addresses {
            self.connect(address)?;
        }
        for peer in &registrations.peers {
            self.connect_to_peer(peer)?;
        }
        Ok(())
    }
}

fn log_rebind(message: &str) {
    crate::diagnostics_log::write(
        crate::diagnostics_log::LogLevel::Warn,
        crate::diagnostics_log::kinds::CONNECT,
        "vpn-bypass",
        message,
    );
}
