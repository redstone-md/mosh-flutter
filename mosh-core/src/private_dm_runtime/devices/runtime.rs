use super::super::*;
use super::DeviceNode;
use super::{invalid, proof::DevicePacket, types::*, DEVICE_CHANNEL, NO_DEVICE_PEERS, RETRY_MS};
use crate::device_link::identity::DeviceIdentity;
use crate::device_link::roster::DeviceRoster;
use std::sync::Arc;

pub(in crate::private_dm_runtime) struct DeviceDmLink {
    node: Box<dyn DeviceNode>,
    last_pump: u64,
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
        });
        runtime
    }

    /// Holds contacts back before any stored chat is described, so none
    /// opens on Moss after a restart mid-sync (`sibling_offers.rs`).
    pub(in crate::private_dm_runtime) fn hold_contacts_on_start(&mut self) {
        let Some(store) = self.sessions.persistence().cloned() else {
            return;
        };
        let Some(link) = self.device_link.as_mut() else {
            return;
        };
        match link.identity(store) {
            Ok(identity) => {
                self.hold_contacts_until_offered(&identity);
            }
            Err(_) => self.transport.hold_back_contacts(true),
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
        self.hold_contacts_until_offered(&identity);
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
        note_own_devices(&self.transport, &identity);
        let mut packets: Vec<_> = (self.hold_contacts_until_offered(&identity).iter())
            .map(|sibling| (sibling.account(), DeviceMessage::OffersWanted))
            .collect();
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
        match packet.message {
            DeviceMessage::Removal(evidence) => {
                self.receive_removal(&identity, &sender, &packet.roster, evidence)
            }
            DeviceMessage::RemovalAck {
                session_id,
                epoch,
                evidence,
            } => self.acknowledge_removal(&sender, &packet.roster, &session_id, epoch, &evidence),
            DeviceMessage::Offer(offer) => {
                same_roster(&identity, &packet.roster)?;
                self.receive_device_offer(&identity, &sender, offer)
            }
            DeviceMessage::OffersWanted => {
                same_roster(&identity, &packet.roster)?;
                self.answer_offers_wanted(&identity, &sender)
            }
            DeviceMessage::OffersDone { sessions } => {
                same_roster(&identity, &packet.roster)?;
                self.receive_offers_done(&identity, &sender, &sessions)
            }
            DeviceMessage::Join(request) => self.authorize_device_join(&identity, &sender, request),
            DeviceMessage::Admission(admission) => {
                self.apply_device_admission(&identity, &sender, &packet.roster, admission)
            }
            DeviceMessage::HistoryRequest(request) => {
                self.receive_history_request(&identity, &sender, &packet.roster, request)
            }
            DeviceMessage::HistoryBatch(batch) => {
                self.receive_history_batch(&identity, &sender, &packet.roster, batch)
            }
            DeviceMessage::RecoveryProbe(probe) => {
                self.receive_recovery_probe(&identity, &sender, &packet.roster, probe)
            }
            DeviceMessage::RecoveryOffer(offer) => {
                self.receive_recovery_offer(&identity, &sender, &packet.roster, offer)
            }
            DeviceMessage::RecoveryPull(pull) => {
                self.receive_recovery_pull(&identity, &sender, &packet.roster, pull)
            }
            DeviceMessage::RecoveryBatch(batch) => {
                self.receive_recovery_batch(&identity, &sender, &packet.roster, batch)
            }
            DeviceMessage::RecoveryEpoch(epoch) => {
                self.receive_recovery_epoch(&identity, &sender, &packet.roster, epoch)
            }
            DeviceMessage::RecoveryRemoval(removal) => {
                self.receive_recovery_removal(&identity, &sender, &packet.roster, removal)
            }
            DeviceMessage::Ack {
                session_id,
                request_id,
                epoch,
            } => self.acknowledge_device_admission(
                &sender,
                &packet.roster,
                &session_id,
                &request_id,
                epoch,
            ),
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
