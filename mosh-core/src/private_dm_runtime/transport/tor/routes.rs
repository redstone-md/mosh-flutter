//! Contact address routes over Tor (MOSH-177, ADR 0056).
//!
//! The owner hosts each address generation as an onion service of its own,
//! keyed from the address secret. An opener dials it and keeps the stream:
//! it first names the reply channels it listens on, then writes its sealed
//! frames, and the owner answers on the same stream. Neither learns the
//! other's IP, and an opener never sees another opener's frames.
//!
//! The registrations outlive the Tor engine: a restart launches every hosted
//! route and dials every joined one again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use futures::stream::BoxStream;
use futures::StreamExt as _;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::framing::{read_frame, write_frame};
use super::network::{Connection, Hosting};
use super::{lock, Shared};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
use crate::stream_transport::{frame_for_channel, framed_message};

/// The first frame on an opener's stream: the reply channels it listens on,
/// one per line.
const LISTEN: &str = "listen";
/// Frames waiting for the runtime. The address is public, so this is apart
/// from the DM inbox: a flood of requests cannot crowd out a chat.
const INBOX_CAP: usize = 128;
/// Frames queued for one stream before a publish is refused.
const QUEUE: usize = 32;
/// Opener streams one hosted route serves at once. The address is public,
/// so a stranger opening stream after stream is turned away past this
/// instead of holding the owner's memory.
pub(super) const OPENERS_MAX: usize = 64;

type Writer = mpsc::Sender<Vec<u8>>;

struct Host {
    channels: Vec<String>,
    service: Option<Hosting>,
    /// Open opener streams, by stream number, with the channels each listens on.
    openers: HashMap<u64, (Vec<String>, Writer)>,
}

/// A joined route: one stream per owner installation the link names
/// (MOSH-178), each listening on `channels`.
struct Guest {
    channels: Vec<String>,
    links: Vec<HostLink>,
}

/// The stream to one owner installation's onion.
struct HostLink {
    onion: OnionAddress,
    writer: Option<Writer>,
    /// The one task that keeps this stream open while the engine runs. It
    /// ends with the guest, so a route left or joined again never has a
    /// second stream knocking the first one out.
    dialer: Option<AbortHandle>,
}

impl Guest {
    fn link(&mut self, onion: OnionAddress) -> Option<&mut HostLink> {
        self.links.iter_mut().find(|link| link.onion == onion)
    }
}

impl Drop for HostLink {
    fn drop(&mut self) {
        if let Some(dialer) = &self.dialer {
            dialer.abort();
        }
    }
}

#[derive(Default)]
struct Inner {
    hosts: HashMap<String, Host>,
    guests: HashMap<String, Guest>,
    inbox: Vec<MossReceivedMessage>,
    next_stream: u64,
}

#[derive(Default)]
pub(super) struct Routes(Mutex<Inner>);

impl Routes {
    pub(super) fn host(&self, room: &str, channels: &[String]) {
        lock(&self.0).hosts.insert(
            room.to_string(),
            Host {
                channels: channels.to_vec(),
                service: None,
                openers: HashMap::new(),
            },
        );
    }

    pub(super) fn join(&self, room: &str, onions: &[OnionAddress], channels: &[String]) {
        let links = onions
            .iter()
            .map(|&onion| HostLink {
                onion,
                writer: None,
                dialer: None,
            })
            .collect();
        lock(&self.0).guests.insert(
            room.to_string(),
            Guest {
                channels: channels.to_vec(),
                links,
            },
        );
    }

    /// Forgets `room`; true when this installation hosted it.
    pub(super) fn leave(&self, room: &str) -> bool {
        let mut inner = lock(&self.0);
        inner.guests.remove(room);
        inner.hosts.remove(room).is_some()
    }

    pub(super) fn hosted(&self) -> Vec<String> {
        lock(&self.0).hosts.keys().cloned().collect()
    }

    pub(super) fn joined(&self) -> Vec<String> {
        lock(&self.0).guests.keys().cloned().collect()
    }

    /// Whether `room` is a route this installation hosts or joined.
    pub(super) fn holds(&self, room: &str) -> bool {
        let inner = lock(&self.0);
        inner.hosts.contains_key(room) || inner.guests.contains_key(room)
    }

    /// Hands a frame to the other side of `room`: from a host to the
    /// openers listening on `channel`, from an opener to every owner
    /// installation it reached. `false` when nobody is there to take it.
    pub(super) fn publish(&self, room: &str, channel: &str, payload: &[u8]) -> bool {
        let Some(frame) = frame_for_channel(channel, payload) else {
            return false;
        };
        let inner = lock(&self.0);
        if let Some(host) = inner.hosts.get(room) {
            let listening = host
                .openers
                .values()
                .filter(|(channels, _)| channels.iter().any(|listened| listened == channel));
            let mut sent = false;
            for (_, writer) in listening {
                sent |= writer.try_send(frame.clone()).is_ok();
            }
            return sent;
        }
        let writers = inner
            .guests
            .get(room)
            .into_iter()
            .flat_map(|guest| &guest.links)
            .filter_map(|link| link.writer.as_ref());
        let mut sent = false;
        for writer in writers {
            sent |= writer.try_send(frame.clone()).is_ok();
        }
        sent
    }

    pub(super) fn drain(&self) -> Vec<MossReceivedMessage> {
        std::mem::take(&mut lock(&self.0).inbox)
    }

    /// The engine stopped: every service and stream is gone with it.
    pub(super) fn stopped(&self) {
        let mut inner = lock(&self.0);
        for host in inner.hosts.values_mut() {
            host.service = None;
            host.openers.clear();
        }
        for link in inner.guests.values_mut().flat_map(|guest| &mut guest.links) {
            link.writer = None;
            link.dialer = None;
        }
    }

    fn take(&self, message: MossReceivedMessage) {
        let mut inner = lock(&self.0);
        if inner.inbox.len() < INBOX_CAP {
            inner.inbox.push(message);
        }
    }
}

/// Launches the onion service of the hosted `room`, unless it runs. A
/// failure is logged; the next engine start tries again.
pub(super) fn launch_host(shared: &Arc<Shared>, room: &str) {
    if let Err(error) = try_launch_host(shared, room) {
        dlog::write(LogLevel::Warn, kinds::ROOM, room, &error);
    }
}

fn try_launch_host(shared: &Arc<Shared>, room: &str) -> Result<(), String> {
    let network = shared.network().ok_or("tor is not running")?;
    if lock(&shared.routes.0)
        .hosts
        .get(room)
        .is_none_or(|host| host.service.is_some())
    {
        return Ok(());
    }
    let hosted = network.host(&super::keys::nickname(room)?)?;
    if let Some(host) = lock(&shared.routes.0).hosts.get_mut(room) {
        host.service = Some(hosted.service);
    }
    tokio::spawn(accept(
        Arc::downgrade(shared),
        room.to_string(),
        hosted.incoming,
    ));
    Ok(())
}

pub(super) async fn accept(
    shared: Weak<Shared>,
    room: String,
    mut incoming: BoxStream<'static, Connection>,
) {
    let slots = Arc::new(tokio::sync::Semaphore::new(OPENERS_MAX));
    while let Some(connection) = incoming.next().await {
        // Past the limit the connection is dropped, which closes it.
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        let serving = serve_opener(shared.clone(), room.clone(), connection);
        tokio::spawn(async move {
            serving.await;
            drop(slot);
        });
    }
}

/// One opener's stream: its listen frame, its frames for the request
/// channels and the owner's answers back.
pub(super) async fn serve_opener<S>(shared: Weak<Shared>, room: String, stream: S)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (mut reader, mut writer) = tokio::io::split(stream);
    let (sender, mut queued) = mpsc::channel::<Vec<u8>>(QUEUE);
    let id = {
        let Some(owner) = shared.upgrade() else {
            return;
        };
        let mut inner = lock(&owner.routes.0);
        inner.next_stream += 1;
        inner.next_stream
    };
    tokio::spawn(async move {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut writer, &frame).await.is_err() {
                break;
            }
        }
    });
    let reply_prefix = format!("{room}-reply-");
    while let Ok(Some(frame)) = read_frame(&mut reader).await {
        let (Some(owner), Some(message)) = (shared.upgrade(), framed_message(&frame)) else {
            break;
        };
        let mut inner = lock(&owner.routes.0);
        let Some(host) = inner.hosts.get_mut(&room) else {
            break;
        };
        if message.channel == LISTEN {
            let listens = String::from_utf8_lossy(&message.payload)
                .lines()
                .filter(|channel| channel.starts_with(&reply_prefix))
                .map(str::to_string)
                .collect();
            host.openers.insert(id, (listens, sender.clone()));
        } else if host.channels.contains(&message.channel) {
            drop(inner);
            owner.routes.take(message);
        }
    }
    if let Some(owner) = shared.upgrade() {
        if let Some(host) = lock(&owner.routes.0).hosts.get_mut(&room) {
            host.openers.remove(&id);
        }
    }
}

/// Starts a dialer for every host of the joined `room` on the engine's
/// `runtime`, unless that host has one.
pub(super) fn keep_dialing(shared: &Arc<Shared>, runtime: &Handle, room: &str) {
    let mut inner = lock(&shared.routes.0);
    let Some(guest) = inner.guests.get_mut(room) else {
        return;
    };
    for link in guest.links.iter_mut().filter(|link| link.dialer.is_none()) {
        let dialer = runtime.spawn(dial(Arc::downgrade(shared), room.to_string(), link.onion));
        link.dialer = Some(dialer.abort_handle());
    }
}

/// Keeps a stream to the host at `onion` of the joined `room` open while
/// it stays joined and the engine runs.
async fn dial(shared: Weak<Shared>, room: String, onion: OnionAddress) {
    let wanted = |owner: &Shared| {
        lock(&owner.routes.0)
            .guests
            .get(&room)
            .filter(|guest| guest.links.iter().any(|link| link.onion == onion))
            .map(|guest| (onion, guest.channels.clone()))
    };
    let carried = |owner: Arc<Shared>, channels, stream| {
        let room = room.clone();
        async move { carry(&owner, &room, onion, channels, stream).await }
    };
    // Nothing hurries a route's dialer: its host is not heard from apart
    // from the stream itself.
    super::dialing::keep_dialing(shared, room.clone(), wanted, carried, None).await;
}

/// Carries one stream to the host at `onion`: the listen frame first, then
/// frames both ways until either side closes it.
pub(super) async fn carry<S>(
    shared: &Shared,
    room: &str,
    onion: OnionAddress,
    channels: Vec<String>,
    stream: S,
) where
    S: AsyncRead + AsyncWrite,
{
    let (mut reader, mut writer) = tokio::io::split(stream);
    let Some(listen) = frame_for_channel(LISTEN, channels.join("\n").as_bytes()) else {
        return;
    };
    if write_frame(&mut writer, &listen).await.is_err() {
        return;
    }
    let (sender, mut queued) = mpsc::channel::<Vec<u8>>(QUEUE);
    with_link(shared, room, onion, |link| link.writer = Some(sender));
    let _logged = LinkLog::open(room);
    let sending = async {
        while let Some(frame) = queued.recv().await {
            if write_frame(&mut writer, &frame).await.is_err() {
                return;
            }
        }
    };
    let hearing = async {
        while let Ok(Some(frame)) = read_frame(&mut reader).await {
            if let Some(message) =
                framed_message(&frame).filter(|message| channels.contains(&message.channel))
            {
                shared.routes.take(message);
            }
        }
    };
    // Each side lives as long as the stream, so neither drops a frame it
    // has half read or half written while the other side is busy.
    tokio::select! {
        () = sending => {}
        () = hearing => {}
    }
    drop(queued);
    with_link(shared, room, onion, |link| {
        link.writer.take_if(|writer| writer.is_closed());
    });
}

/// Writes a link's open line, and its closed line however the link ends,
/// an aborted dialer included.
struct LinkLog<'a>(&'a str);

impl<'a> LinkLog<'a> {
    fn open(room: &'a str) -> Self {
        dlog::detailed::write_detailed(kinds::NETWORK, room, "onion link open");
        Self(room)
    }
}

impl Drop for LinkLog<'_> {
    fn drop(&mut self) {
        dlog::detailed::write_detailed(kinds::NETWORK, self.0, "onion link closed");
    }
}

/// Changes the link to `onion` that `room` keeps, while there is one.
fn with_link(shared: &Shared, room: &str, onion: OnionAddress, change: impl FnOnce(&mut HostLink)) {
    if let Some(link) = lock(&shared.routes.0)
        .guests
        .get_mut(room)
        .and_then(|guest| guest.link(onion))
    {
        change(link);
    }
}
