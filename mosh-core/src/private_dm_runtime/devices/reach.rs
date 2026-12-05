//! How this DM reaches the counterpart's devices: connects, onions and
//! whether the device outbox may send.
use super::super::*;

impl PrivateDmSession {
    pub(in crate::private_dm_runtime) fn connect_devices(&mut self) {
        let Some(membership) = &self.membership else {
            return;
        };
        let local = hex::encode(self.crypto.signer_public());
        for client in &membership.topology.clients {
            if client.mls_signer == local {
                continue;
            }
            if let Ok(device) = client.device().map(|device| device.account()) {
                if !self.device_connect_requested.contains(&device)
                    && self.transport.connect_peer(&device).is_ok()
                {
                    dlog::write(
                        LogLevel::Info,
                        kinds::CONNECT,
                        &self.session_id,
                        &format!("connect_peer requested for {device}"),
                    );
                    self.device_connect_requested.insert(device);
                }
            }
        }
    }

    /// The accounts of the counterpart's linked devices, which take the
    /// counterpart's route.
    pub(in crate::private_dm_runtime) fn counterpart_device_accounts(&self) -> Vec<AccountId> {
        let Some(membership) = &self.membership else {
            return Vec::new();
        };
        membership
            .topology
            .clients
            .iter()
            .filter(|client| !membership.topology.own(&client.mls_signer))
            .filter_map(|client| client.device().ok())
            .map(|device| device.account())
            .collect()
    }

    /// Every other device in the chat that named its onion, the
    /// counterpart's and our own.
    pub(in crate::private_dm_runtime) fn device_onions(&self) -> Vec<RoomMember> {
        let Some(membership) = &self.membership else {
            return Vec::new();
        };
        let own_signer = hex::encode(self.crypto.signer_public());
        membership
            .topology
            .clients
            .iter()
            .filter(|client| client.mls_signer != own_signer && client.onion.is_some())
            .filter_map(|client| {
                Some(RoomMember::new(
                    client.device().ok()?.account(),
                    client.onion,
                ))
            })
            .collect()
    }

    /// The best path to any of the counterpart's devices, by `reach`.
    pub(in crate::private_dm_runtime) fn peer_device_reach(
        &self,
        reach: &impl Fn(&AccountId) -> PeerTransport,
    ) -> Option<PeerTransport> {
        let membership = self
            .membership
            .as_ref()
            .filter(|membership| membership.live())?;
        let reaches = membership
            .topology
            .clients
            .iter()
            .filter(|client| !membership.topology.own(&client.mls_signer))
            .filter_map(|client| client.device().ok())
            .map(|device| reach(&device.account()));
        Some(
            reaches.fold(PeerTransport::None, |best, reach| match (best, reach) {
                (PeerTransport::Direct, _) | (_, PeerTransport::Direct) => PeerTransport::Direct,
                (PeerTransport::Relayed, _) | (_, PeerTransport::Relayed) => PeerTransport::Relayed,
                (PeerTransport::Tor, _) | (_, PeerTransport::Tor) => PeerTransport::Tor,
                _ => PeerTransport::None,
            }),
        )
    }

    pub(in crate::private_dm_runtime) fn device_outbox_ready(&self) -> bool {
        if self
            .membership
            .as_ref()
            .is_some_and(|m| m.revoked || m.pending_removal())
        {
            return false;
        }
        !self.devices_live()
            || (self.state == DmSessionState::Connected
                && self
                    .membership
                    .as_ref()
                    .is_some_and(|membership| membership.delivery.is_none()))
    }
}
