use super::*;

impl DmTransport for MemoryTransport {
    fn contact_routes(&self) -> Option<&dyn super::super::ContactRoutes> {
        Some(self)
    }

    fn sign_as_installation(
        &self,
        context: &crate::org_envelope::OrgContext,
        payload: &[u8],
    ) -> Result<crate::org_envelope::OrgSigned, String> {
        let identity = self
            .identity
            .as_ref()
            .ok_or("memory endpoint has no identity")?;
        Ok(crate::org_envelope::sign(identity, context, payload))
    }

    fn set_room_known_peers(&self, room: &str, peers: &[AccountId]) -> Result<(), String> {
        let peers = peers.iter().map(|peer| peer.to_string()).collect();
        self.net
            .lock()
            .endpoints
            .get_mut(&self.account)
            .unwrap()
            .room_discovery
            .insert(room.to_string(), peers);
        Ok(())
    }

    fn authenticate_invite(
        &self,
        invite: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<String, String> {
        match self.identity.as_ref() {
            Some(identity) => {
                super::super::super::invite_ownership::sign_invite(invite, identity, crypto)
            }
            None => Ok(invite.to_string()),
        }
    }

    fn authenticate_key_package(
        &self,
        payload: &[u8],
        mesh: &str,
        crypto: &crate::mls_crypto::MlsSessionCrypto,
    ) -> Result<Option<String>, String> {
        self.identity
            .as_ref()
            .map(|identity| sign_key_package(identity, crypto, mesh, payload))
            .transpose()
    }

    fn open_room(
        &self,
        room: &str,
        _channels: &[String],
        _listen_port: u16,
        _static_peer: Option<String>,
    ) -> Result<(), String> {
        let mut state = self.net.lock();
        if let Some(endpoint) = state.endpoints.get_mut(&self.account) {
            endpoint.rooms_opened.push(room.to_string());
            endpoint.open_rooms.insert(room.to_string());
            endpoint.quiet_rooms.remove(room);
        }
        Ok(())
    }

    fn note_counterpart(&self, _room: &str, counterpart: &super::super::Counterpart) {
        let (Some(account), Some(onion)) = (counterpart.accounts.first(), counterpart.onion) else {
            return;
        };
        let mut state = self.net.lock();
        if let Some(endpoint) = state.endpoints.get_mut(&self.account) {
            endpoint
                .known_onions
                .insert(account.as_str().to_owned(), onion);
        }
    }

    fn demand(&self) {
        if let Some(endpoint) = self.net.lock().endpoints.get_mut(&self.account) {
            endpoint.started = true;
        }
    }

    fn local_onion(&self) -> Option<crate::onion_address::OnionAddress> {
        self.net.lock().onions.then(|| onion_of(&self.account))
    }

    fn close_room(&self, room: &str, _channels: &[String], _label: &str) {
        if let Some(endpoint) = self.net.lock().endpoints.get_mut(&self.account) {
            endpoint.open_rooms.remove(room);
            endpoint.quiet_rooms.remove(room);
        }
    }

    fn quiet_room(&self, room: &str) {
        if let Some(endpoint) = self.net.lock().endpoints.get_mut(&self.account) {
            endpoint.quiet_rooms.insert(room.to_string());
        }
    }

    fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> Result<(), PublishError> {
        let mut state = self.net.lock();
        state
            .publish_on_route(&self.account, room, channel, payload)
            .unwrap_or_else(|| state.publish_over_links(&self.account, room, channel, payload))
    }

    fn connect_peer(&self, peer: &AccountId) -> Result<(), String> {
        let mut state = self.net.lock();
        if let Some(endpoint) = state.endpoints.get_mut(&self.account) {
            endpoint.connect_requests.push(peer.to_string());
        }
        Ok(())
    }

    fn reach(&self, peer: &AccountId) -> PeerTransport {
        let state = self.net.lock();
        if state.reports_fail(&self.account) {
            return PeerTransport::None;
        }
        state
            .link_to(&self.account, peer)
            .map_or(PeerTransport::None, Link::visible_reach)
    }

    fn reach_in(&self, peer: &AccountId, info: &MeshInfo) -> PeerTransport {
        let state = self.net.lock();
        state
            .dial_node(&self.account, peer)
            .map_or(PeerTransport::None, |node| reach_of(&node, info))
    }

    fn local_account(&self) -> Option<AccountId> {
        Some(AccountId::new(self.account.as_str()))
    }

    fn mesh_info(&self) -> Option<MeshInfo> {
        let mut state = self.net.lock();
        state.endpoints.get_mut(&self.account)?.mesh_reports += 1;
        if state.reports_fail(&self.account) {
            return None;
        }
        let peer_details = self.reachable_peers(&state);
        Some(MeshInfo {
            mesh_id: "memory".to_string(),
            peer_count: peer_details.len() as i32,
            peer_details,
            ..Default::default()
        })
    }

    /// A stream frame lands on the far end under the reserved stream
    /// channel, framed, exactly the way the moss stream callback files it.
    /// A drop rule sees the channel inside the frame.
    fn send_to_peer_stream(&self, peer: &AccountId, payload: &[u8]) -> Result<(), String> {
        let mut state = self.net.lock();
        let link = state.link_to(&self.account, peer);
        let reachable = link.is_some_and(|link| link.visible_reach() != PeerTransport::None);
        let dropped = link
            .and_then(|link| link.drop_if.as_ref())
            .zip(crate::stream_transport::framed_message(payload))
            .is_some_and(|(rule, frame)| rule(&frame.channel, &frame.payload));
        let Some(endpoint) = state.endpoints.get_mut(&self.account) else {
            return Err("no such endpoint".to_string());
        };
        endpoint.stream_attempts += 1;
        let sender = stream_inbox_channel(&endpoint.node);
        if endpoint.fail_streams || !reachable {
            return Err("stream refused".to_string());
        }
        if dropped {
            return Ok(());
        }
        if let Some(target) = state.endpoints.get_mut(peer.as_str()) {
            target.inbox.push(MossReceivedMessage {
                channel: sender,
                payload: payload.to_vec(),
            });
        }
        Ok(())
    }

    fn drain(&self) -> Vec<MossReceivedMessage> {
        let mut state = self.net.lock();
        state
            .endpoints
            .get_mut(&self.account)
            .map(|endpoint| std::mem::take(&mut endpoint.inbox))
            .unwrap_or_default()
            .into_iter()
            .map(passthrough_or_deframe)
            .collect()
    }

    fn node_addressing(&self) -> Option<&dyn NodeAddressing> {
        Some(self)
    }

    fn call_packets(&self) -> Option<&dyn CallPackets> {
        Some(self)
    }
}

impl NodeAddressing for MemoryTransport {
    fn local_address(&self) -> Option<crate::node_addresses::NodeAddress> {
        self.net.lock().local_address(&self.account)
    }

    fn learn_address(
        &self,
        account: &AccountId,
        address: crate::node_addresses::NodeAddress,
    ) -> bool {
        self.net.lock().learn(&self.account, account, address)
    }

    fn rotate_address(&self) {
        self.net.lock().move_to_new_node(&self.account);
    }
}

impl CallPackets for MemoryTransport {
    fn enable_call_packets(&self) -> Result<(), String> {
        Ok(())
    }

    /// The packet lands tagged with the sender's node, the way Moss files
    /// it. A drop rule sees the channel the receiver will read.
    fn send_call_packet(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let mut state = self.net.lock();
        if let Some(endpoint) = state.endpoints.get_mut(&self.account) {
            endpoint.direct_call_packets += 1;
        }
        let link = state
            .link_to(&self.account, peer)
            .filter(|link| link.visible_reach() != PeerTransport::None)
            .ok_or("peer unreachable")?;
        let channel = call_packet_channel(&AccountId::new(self.account.as_str()));
        if link
            .drop_if
            .as_ref()
            .is_some_and(|rule| rule(&channel, packet))
        {
            return Ok(());
        }
        let sender = state.node_of(&self.account).ok_or("sender missing")?;
        let wire_channel = format!("{}{sender}", crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX);
        let target = state
            .endpoints
            .get_mut(peer.as_str())
            .ok_or("peer missing")?;
        target.packet_inbox.push(MossReceivedMessage {
            channel: wire_channel,
            payload: packet.to_vec(),
        });
        Ok(())
    }

    fn call_onion(&self) -> Option<Arc<dyn super::super::CallOnion>> {
        Some(Arc::new(super::onion::MemoryCallOnion {
            net: Arc::clone(&self.net),
            account: self.account.clone(),
        }))
    }

    fn drain_call_packets(&self) -> Vec<MossReceivedMessage> {
        let mut state = self.net.lock();
        let packets = state
            .endpoints
            .get_mut(&self.account)
            .map(|endpoint| std::mem::take(&mut endpoint.packet_inbox))
            .unwrap_or_default();
        packets
            .into_iter()
            .filter_map(|packet| {
                let node = packet
                    .channel
                    .strip_prefix(crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX)?;
                let sender = state
                    .sender_account(&self.account, node)
                    .or_else(|| state.onion.sender(&self.account, node))?;
                let sender = AccountId::new(sender);
                Some(MossReceivedMessage {
                    channel: call_packet_channel(&sender),
                    payload: packet.payload,
                })
            })
            .collect()
    }
}
