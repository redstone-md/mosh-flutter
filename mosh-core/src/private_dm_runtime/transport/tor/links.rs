//! One outgoing Tor stream per counterpart, kept open by its own dialer.
//!
//! A peer is reachable exactly while its stream is up. The far end never
//! writes on a stream we opened, so a read that returns means it is gone,
//! and the dialer opens a new one after a backoff. A peer once asked for is
//! dialled again by every later start of the engine.

use std::collections::HashMap;
use std::sync::{Mutex, Weak};
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::sync::mpsc;

use super::framing::write_frame;
use super::network::{Connection, PORT};
use super::{lock, Shared};
use crate::account_id::AccountId;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::onion_address::OnionAddress;

/// Frames queued for a stream before a send is refused.
const QUEUE: usize = 64;
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Link {
    onion: Option<OnionAddress>,
    writer: Option<mpsc::Sender<Vec<u8>>>,
    /// Someone asked to reach this peer; a running engine has a dialer for it.
    asked: bool,
}

#[derive(Default)]
pub(super) struct Links(Mutex<HashMap<AccountId, Link>>);

impl Links {
    pub(super) fn set_onion(&self, peer: &AccountId, onion: OnionAddress) {
        lock(&self.0).entry(peer.clone()).or_default().onion = Some(onion);
    }

    fn onion_of(&self, peer: &AccountId) -> Option<OnionAddress> {
        lock(&self.0).get(peer)?.onion
    }

    /// Claims the dialer for `peer`: true when the caller should start one.
    pub(super) fn begin_dial(&self, peer: &AccountId) -> Result<bool, String> {
        let mut links = lock(&self.0);
        let link = links
            .get_mut(peer)
            .filter(|link| link.onion.is_some())
            .ok_or_else(|| format!("no onion address known for {peer}"))?;
        Ok(!std::mem::replace(&mut link.asked, true))
    }

    fn end_dial(&self, peer: &AccountId) {
        if let Some(link) = lock(&self.0).get_mut(peer) {
            link.asked = false;
        }
    }

    /// The peers a fresh engine dials.
    pub(super) fn wanted(&self) -> Vec<AccountId> {
        lock(&self.0)
            .iter()
            .filter(|(_, link)| link.asked)
            .map(|(peer, _)| peer.clone())
            .collect()
    }

    /// The engine stopped: no stream is up any more.
    pub(super) fn stopped(&self) {
        for link in lock(&self.0).values_mut() {
            link.writer = None;
        }
    }

    pub(super) fn is_live(&self, peer: &AccountId) -> bool {
        lock(&self.0)
            .get(peer)
            .and_then(|link| link.writer.as_ref())
            .is_some_and(|writer| !writer.is_closed())
    }

    pub(super) fn send(&self, peer: &AccountId, frame: &[u8]) -> Result<(), String> {
        let links = lock(&self.0);
        let writer = links
            .get(peer)
            .and_then(|link| link.writer.as_ref())
            .ok_or("no tor stream to this peer")?;
        writer
            .try_send(frame.to_vec())
            .map_err(|error| error.to_string())
    }

    fn attach(&self, peer: &AccountId, writer: mpsc::Sender<Vec<u8>>) {
        lock(&self.0).entry(peer.clone()).or_default().writer = Some(writer);
    }

    fn detach(&self, peer: &AccountId) {
        if let Some(link) = lock(&self.0).get_mut(peer) {
            link.writer = None;
        }
    }
}

/// Keeps a stream to `peer` open for as long as the transport lives.
pub(super) async fn dial(shared: Weak<Shared>, peer: AccountId) {
    let mut retry = FIRST_RETRY;
    loop {
        let Some(owner) = shared.upgrade() else {
            return;
        };
        let Some(onion) = owner.links.onion_of(&peer) else {
            owner.links.end_dial(&peer);
            return;
        };
        if let Some(network) = owner.network() {
            match network.connect(onion.to_string(), PORT).await {
                Ok(stream) => {
                    retry = FIRST_RETRY;
                    carry(&owner, &peer, stream).await;
                }
                Err(error) => dlog::write(
                    LogLevel::Info,
                    kinds::CONNECT,
                    peer.as_str(),
                    &format!("tor connect failed: {error}"),
                ),
            }
        }
        drop(owner);
        tokio::time::sleep(retry).await;
        retry = (retry * 2).min(LAST_RETRY);
    }
}

/// Writes queued frames to `stream` until either side gives up on it.
async fn carry(shared: &Shared, peer: &AccountId, stream: Connection) {
    let (mut reader, mut writer) = tokio::io::split(stream);
    let (sender, mut queued) = mpsc::channel::<Vec<u8>>(QUEUE);
    shared.links.attach(peer, sender);
    let mut probe = [0; 1];
    loop {
        tokio::select! {
            frame = queued.recv() => match frame {
                Some(frame) if write_frame(&mut writer, &frame).await.is_ok() => {}
                _ => break,
            },
            _ = reader.read(&mut probe) => break,
        }
    }
    shared.links.detach(peer);
}
