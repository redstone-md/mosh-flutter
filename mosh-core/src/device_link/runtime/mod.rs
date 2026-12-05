mod actions;
mod approval;
mod contact;
mod deletion;
mod exchange;
#[cfg(test)]
mod legacy_tests;
mod name_pull;
mod names;
#[cfg(test)]
mod names_tests;
mod plus;
mod receive;
mod revocation;
mod service;

use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::identity::{DeviceIdentity, PendingJoin};
use super::qr::PairingQr;
use super::roster::DeviceRoster;
use super::transport::LinkTransport;
use super::types::{
    DeviceDescriptor, DeviceLinkError, DeviceLinkErrorKind, DeviceLinkPhase,
    DeviceLinkRole as Role, DeviceLinkSnapshot, Result,
};
use crate::persistence::Persistence;
use crate::shared_node::SharedMossNode;
use exchange::Exchange;

pub struct DeviceLinkRuntime {
    identity: DeviceIdentity,
    transport: LinkTransport,
    exchange: Option<Exchange>,
    phase: DeviceLinkPhase,
    error: Option<DeviceLinkErrorKind>,
    delivery_last_send: Option<Instant>,
    delivery_started: Instant,
    roster_last_send: Option<Instant>,
    names: crate::chat_names::ChatNames,
    names_last_pull: Option<Instant>,
    names_peer_digests: std::collections::HashMap<String, String>,
    names_initial_pulls: std::collections::HashMap<String, String>,
    names_pending_pages: std::collections::HashMap<String, names::NamePageRequest>,
    deletion_last_pull: Option<Instant>,
    deletion_digests: std::collections::HashMap<String, String>,
    deletion_pages: std::collections::HashMap<String, deletion::DeletionPage>,
    deletion_fragments: crate::message_deletion::fragment_buffer::FragmentBuffer,
    plus_sync: plus::SyncState,
    contact_sync: contact::ContactSync,
}

impl DeviceLinkRuntime {
    pub fn open(shared: Arc<SharedMossNode>, store: Arc<Persistence>) -> Result<Self> {
        Self::with_transport(LinkTransport::new(shared)?, store)
    }

    fn with_transport(transport: LinkTransport, store: Arc<Persistence>) -> Result<Self> {
        let identity = DeviceIdentity::open(store, transport.account()?.as_str())?;
        let names = identity
            .chat_names()
            .map_err(super::identity::storage_error)?;
        let exchange = identity
            .record
            .pending
            .as_ref()
            .map(|pending| Exchange::resume(pending, &identity))
            .transpose()?;
        let phase = if identity.record.delivery.is_some() {
            DeviceLinkPhase::Delivering
        } else if exchange.is_some() {
            DeviceLinkPhase::AwaitingConfirmation
        } else {
            DeviceLinkPhase::Idle
        };
        let mut runtime = Self {
            identity,
            transport,
            exchange,
            phase,
            error: None,
            delivery_last_send: None,
            delivery_started: Instant::now(),
            roster_last_send: None,
            names,
            names_last_pull: None,
            names_peer_digests: std::collections::HashMap::new(),
            names_initial_pulls: std::collections::HashMap::new(),
            names_pending_pages: std::collections::HashMap::new(),
            deletion_last_pull: None,
            deletion_digests: Default::default(),
            deletion_pages: Default::default(),
            deletion_fragments: Default::default(),
            plus_sync: Default::default(),
            contact_sync: Default::default(),
        };
        runtime.expire()?;
        Ok(runtime)
    }

    pub fn snapshot(&mut self) -> Result<DeviceLinkSnapshot> {
        self.service()?;
        let exchange = self.exchange.as_ref();
        let joining = exchange.filter(|e| e.role == Role::Joining);
        let confirmation_code = match joining {
            Some(e) if e.trusted.is_some() && e.base.is_some() => Some(e.qr.code(
                &e.base.as_ref().unwrap().digest()?,
                e.trusted.as_ref().unwrap(),
                e.joining.as_ref().unwrap(),
            )?),
            _ => None,
        };
        Ok(DeviceLinkSnapshot {
            role: exchange.map(|e| e.role).or_else(|| {
                self.identity
                    .record
                    .delivery
                    .as_ref()
                    .map(|_| Role::Authorizing)
            }),
            revoked: self.identity.revoked()?,
            revocations: self.identity.revocations()?,
            user_id: self.identity.roster().user_id(),
            own_device_id: self.identity.device().device_id.clone(),
            devices: self.identity.roster().devices()?,
            can_join: self.identity.can_join()?,
            phase: self.phase,
            qr_uri: exchange
                .filter(|e| e.role == Role::Authorizing && self.phase == DeviceLinkPhase::ShowingQr)
                .map(|e| e.qr.uri())
                .transpose()?,
            expires_at: exchange.map(|e| e.qr.expires_at),
            confirmation_code,
            pending_device: exchange.and_then(|e| match e.role {
                Role::Authorizing => e.joining.clone(),
                Role::Joining => e.trusted.clone(),
            }),
            error: self.error,
        })
    }

    fn ensure_idle(&self) -> Result<()> {
        if self.exchange.is_some() || self.identity.record.delivery.is_some() {
            return Err(DeviceLinkError::new(DeviceLinkErrorKind::Busy));
        }
        Ok(())
    }

    fn fail(&mut self, kind: DeviceLinkErrorKind) -> Result<()> {
        if let Some(exchange) = &self.exchange {
            let mut record = self.identity.record.clone();
            record.pending = None;
            record.consume(&exchange.qr, now());
            self.identity.update(record)?;
        }
        self.exchange = None;
        self.phase = DeviceLinkPhase::Failed;
        self.error = Some(kind);
        Ok(())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
mod certificate;
