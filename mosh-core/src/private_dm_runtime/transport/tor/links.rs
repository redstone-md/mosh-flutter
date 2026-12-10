//! One outgoing Tor stream per counterpart, kept open by its own dialer.
//!
//! A peer is reachable exactly while its stream is up. The far end never
//! writes on a stream we opened, so a read that returns means it is gone,
//! and the dialer (`dialing.rs`) opens a new one after a backoff. A peer
//! once asked for is dialled again by every later start of the engine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use tokio::io::AsyncReadExt as _;
use tokio::sync::{mpsc, Notify};

use super::framing::write_frame;
use super::network::Connection;
use super::{lock, Shared};
use crate::account_id::AccountId;
use crate::onion_address::OnionAddress;

/// Frames queued for a stream before a send is refused.
const QUEUE: usize = 64;

#[derive(Default)]
struct Link {
    onion: Option<OnionAddress>,
    writer: Option<mpsc::Sender<Vec<u8>>>,
    /// Someone asked to reach this peer; a running engine has a dialer for it.
    asked: bool,
    /// Ends the dialer's wait before its next connect ([`Links::hurry`]).
    hurry: Arc<Notify>,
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

    /// `peer` was just heard, so its onion service is up: a dialer waiting
    /// out a backoff connects now. Nothing to do while its stream is up.
    pub(super) fn hurry(&self, peer: &AccountId) {
        if let Some(link) = lock(&self.0).get(peer) {
            if link.writer.as_ref().is_none_or(mpsc::Sender::is_closed) {
                link.hurry.notify_one();
            }
        }
    }

    /// What [`Self::hurry`] signals to `peer`'s dialer.
    fn hurry_signal(&self, peer: &AccountId) -> Option<Arc<Notify>> {
        Some(Arc::clone(&lock(&self.0).get(peer)?.hurry))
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
    let Some(hurry) = shared
        .upgrade()
        .and_then(|owner| owner.links.hurry_signal(&peer))
    else {
        return;
    };
    let wanted = |owner: &Shared| match owner.links.onion_of(&peer) {
        Some(onion) => Some((onion, ())),
        None => {
            owner.links.end_dial(&peer);
            None
        }
    };
    let carried = |owner: std::sync::Arc<Shared>, (), stream| {
        let peer = peer.clone();
        async move { carry(&owner, &peer, stream).await }
    };
    let label = peer.to_string();
    super::dialing::keep_dialing(shared, label, wanted, carried, Some(&hurry)).await;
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
