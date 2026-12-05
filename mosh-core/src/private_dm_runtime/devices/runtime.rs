use super::super::*;
use super::DeviceNode;
use super::{invalid, proof::DevicePacket, types::*, DEVICE_CHANNEL, NO_DEVICE_PEERS, RETRY_MS};
use crate::device_link::identity::DeviceIdentity;
use crate::device_link::roster::DeviceRoster;
use crate::device_link::types::DeviceDescriptor;
use std::collections::BTreeSet;
use std::sync::Arc;

pub(in crate::private_dm_runtime) struct DeviceDmLink {
    node: Box<dyn DeviceNode>,
    last_pump: u64,
    /// What each sibling said it took of the contacts this device holds
    /// back (`sibling_holds.rs`).
    pub(super) told: HashMap<AccountId, BTreeSet<AccountId>>,
}

impl DeviceDmLink {
    pub(super) fn identity(&mut self, store: Arc<Persistence>) -> Result<DeviceIdentity> {
        let account = self.node.account(&store)?;
        DeviceIdentity::open(store, account.as_str()).map_err(|_| invalid())
    }
}

impl PrivateDmRuntime {
    /// A runtime whose linked devices speak for `node`: `from_shared_node`
    /// passes the shared moss node, a test its in-memory endpoint.
    pub(in crate::private_dm_runtime) fn with_device_node(
        transport: Arc<dyn DmTransport>,
        attachment_store: Arc<AttachmentStore>,
        persistence: Arc<Persistence>,
        node: impl DeviceNode + 'static,
    ) -> Self {
        let mut runtime = Self::with_transport(transport, attachment_store, Some(persistence));
        runtime.device_link = Some(DeviceDmLink {
            node: Box::new(node),
            last_pump: 0,
            told: HashMap::new(),
        });
        runtime
    }

    /// Holds back what the siblings do before any stored chat is
    /// described, so none opens on Moss after a restart
    /// (`sibling_holds.rs`).
    pub(in crate::private_dm_runtime) fn follow_siblings_on_start(&mut self) {
        let Some(store) = self.sessions.persistence().cloned() else {
            return;
        };
        let Some(link) = self.device_link.as_mut() else {
            return;
        };
        match link.identity(store) {
            Ok(identity) => {
                self.follow_siblings(&identity);
            }
            Err(_) => self.transport.follow_siblings(SiblingHolds::Unknown),
        }
    }

    pub(in crate::private_dm_runtime) fn prepare_devices(&mut self) {
        for session in self.sessions.values_mut() {
            session.device_signer = None;
        }
        let Some(store) = self.sessions.persistence().cloned() else {
            return;
        };
        let Some(link) = self.device_link.as_mut() else {
            return;
        };
        let Ok(identity) = link.identity(store.clone()) else {
            return;
        };
        self.follow_siblings(&identity);
        if let Err(error) = self.reconcile_revocations(&identity) {
            device_error("revocation", error);
        }
        for session in self.sessions.values_mut() {
            if let Err(error) = session.refresh_device_identity(&identity) {
                device_error(&session.session_id, error);
            }
        }
    }

    pub(in crate::private_dm_runtime) fn pump_devices(&mut self, now: u64) {
        let Some(link) = self.device_link.as_mut() else {
            return;
        };
        if now.saturating_sub(link.last_pump) < RETRY_MS {
            return;
        }
        link.last_pump = now;
        let Some(store) = self.sessions.persistence().cloned() else {
            return;
        };
        let Ok(identity) = link.identity(store.clone()) else {
            return;
        };
        let told = link.told.clone();
        note_own_devices(&self.transport, &identity);
        let mut packets = self.sibling_packets(&identity, &told);
        for session in self.sessions.values_mut() {
            if session.device_signer.is_none() {
                continue;
            }
            if let Ok(recovery) = session.recovery_packets(&store, now) {
                packets.extend(recovery);
            }
            packets.extend(session.device_packets(&identity));
            packets.extend(session.removal_packets());
            session.publish_identity_claim(&identity, now);
        }
        for (peer, message) in packets {
            let _ = send_packet(&self.transport, &identity, &peer, message);
        }
    }

    pub(in crate::private_dm_runtime) fn receive_device_packet(
        &mut self,
        bytes: &[u8],
    ) -> Result<()> {
        if self.device_link.is_none() {
            return Err(invalid());
        }
        let store = self.sessions.persistence().cloned().ok_or_else(invalid)?;
        let own = self.transport.local_account().ok_or_else(invalid)?;
        let identity = DeviceIdentity::open(store, own.as_str()).map_err(|_| invalid())?;
        let packet = DevicePacket::open(bytes, own.as_str())?;
        let sender = packet.device()?;
        self.route_device_message(&identity, &sender, &packet.roster, packet.message)
    }

    /// Hands an opened packet's message from `from`, sent under `roster`,
    /// to the step that takes it.
    fn route_device_message(
        &mut self,
        id: &DeviceIdentity,
        from: &DeviceDescriptor,
        roster: &DeviceRoster,
        message: DeviceMessage,
    ) -> Result<()> {
        match message {
            DeviceMessage::Removal(evidence) => self.receive_removal(id, from, roster, evidence),
            DeviceMessage::RemovalAck {
                session_id,
                epoch,
                evidence,
            } => self.acknowledge_removal(from, roster, &session_id, epoch, &evidence),
            DeviceMessage::Offer(offer) => {
                same_roster(id, roster)?;
                self.receive_device_offer(id, from, offer)
            }
            DeviceMessage::HeldContacts(held) => self.receive_held_contacts(id, from, held),
            DeviceMessage::HeldContactsTaken(taken) => {
                self.receive_held_contacts_taken(id, from, taken)
            }
            DeviceMessage::Join(request) => self.authorize_device_join(id, from, request),
            DeviceMessage::Admission(admission) => {
                self.apply_device_admission(id, from, roster, admission)
            }
            DeviceMessage::HistoryRequest(r) => self.receive_history_request(id, from, roster, r),
            DeviceMessage::HistoryBatch(batch) => {
                self.receive_history_batch(id, from, roster, batch)
            }
            DeviceMessage::RecoveryProbe(p) => self.receive_recovery_probe(id, from, roster, p),
            DeviceMessage::RecoveryOffer(o) => self.receive_recovery_offer(id, from, roster, o),
            DeviceMessage::RecoveryPull(pull) => self.receive_recovery_pull(id, from, roster, pull),
            DeviceMessage::RecoveryBatch(b) => self.receive_recovery_batch(id, from, roster, b),
            DeviceMessage::RecoveryEpoch(e) => self.receive_recovery_epoch(id, from, roster, e),
            DeviceMessage::RecoveryRemoval(r) => self.receive_recovery_removal(id, from, roster, r),
            DeviceMessage::Ack {
                session_id,
                request_id,
                epoch,
            } => self.acknowledge_device_admission(from, roster, &session_id, &request_id, epoch),
        }
    }
}

/// Own-device packets that hand chats over are taken only from a sibling
/// on the same roster.
fn same_roster(identity: &DeviceIdentity, roster: &DeviceRoster) -> Result<()> {
    let digest = |roster: &DeviceRoster| roster.digest().map_err(|_| invalid());
    if digest(roster)? != digest(identity.roster())? {
        return Err(invalid());
    }
    Ok(())
}

/// Tells the transport which installations are this user's other devices
/// now, so the route policy trusts them in every room.
fn note_own_devices(transport: &Arc<dyn DmTransport>, identity: &DeviceIdentity) {
    let Ok(devices) = identity.roster().devices() else {
        return;
    };
    let own = identity.device().account();
    let others: Vec<AccountId> = devices
        .iter()
        .map(|device| device.account())
        .filter(|device| *device != own)
        .collect();
    transport.note_own_devices(&others);
}

pub(super) fn send_packet(
    transport: &Arc<dyn DmTransport>,
    identity: &DeviceIdentity,
    peer: &AccountId,
    message: DeviceMessage,
) -> Result<()> {
    let unreachable = || PrivateDmRuntimeError::Moss(NO_DEVICE_PEERS.into());
    transport.connect_peer(peer).map_err(|_| unreachable())?;
    if transport.reach(peer) == PeerTransport::None {
        return Err(unreachable());
    }
    let packet = DevicePacket::seal(identity, peer.as_str(), message)?;
    let framed =
        crate::stream_transport::frame_for_channel(DEVICE_CHANNEL, &packet).ok_or_else(invalid)?;
    transport
        .send_to_peer_frame(peer, &framed)
        .map_err(PrivateDmRuntimeError::Moss)
}

pub(super) fn device_error(session: &str, error: PrivateDmRuntimeError) {
    dlog::write(LogLevel::Warn, kinds::VERIFY, session, &error.to_string());
}
