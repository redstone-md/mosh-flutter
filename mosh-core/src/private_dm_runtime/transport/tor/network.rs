//! What the Tor transport needs of the network under it: a connection to an
//! address through it, and an onion service hosted on it. arti is the
//! network the app runs (`service`); debug test runs may stand a loopback
//! network in for it (`loopback`).

use std::any::Any;
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::StreamExt as _;
use tokio::io::{AsyncRead, AsyncWrite};
use tor_hsservice::HsNickname;

use super::keys::{nickname, DM_SERVICE};
use super::{lock, routes, Shared};

/// The virtual port Mosh listens on behind its onion addresses.
pub(super) const PORT: u16 = 443;

/// A byte stream through the network, both ways.
pub(super) trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

pub(super) type Connection = Box<dyn Duplex>;

/// Keeps a hosted onion service up; dropping it takes the service down.
pub(super) type Hosting = Box<dyn Any + Send + Sync>;

/// An onion service this installation hosts.
pub(super) struct Hosted {
    pub(super) service: Hosting,
    /// Every connection made to the service's port.
    pub(super) incoming: BoxStream<'static, Connection>,
}

pub(super) trait Network: Send + Sync {
    /// A connection to `host:port` through the network: an onion service,
    /// or an address outside it for the wake tunnel.
    fn connect(&self, host: String, port: u16) -> BoxFuture<'static, Result<Connection, String>>;

    /// Hosts the onion service whose key the keystore keeps under `name`.
    fn host(&self, name: &HsNickname) -> Result<Hosted, String>;
}

/// Puts `network` to work: dials go through it from now on, and it hosts
/// this installation's DM service and every contact route it hosts. Runs on
/// the engine's runtime; the DM service stays up while the result lives.
pub(super) fn go_online(
    shared: &Arc<Shared>,
    network: Arc<dyn Network>,
) -> Result<Hosting, String> {
    *lock(&shared.network) = Some(Arc::clone(&network));
    let dm = network.host(&nickname(DM_SERVICE)?)?;
    tokio::spawn(receive_all(Arc::downgrade(shared), dm.incoming));
    for room in shared.routes.hosted() {
        tokio::spawn(routes::keep_hosted(Arc::downgrade(shared), room));
    }
    Ok(dm.service)
}

/// Files the frames of every connection to the DM service.
async fn receive_all(
    shared: std::sync::Weak<Shared>,
    mut incoming: BoxStream<'static, Connection>,
) {
    while let Some(connection) = incoming.next().await {
        tokio::spawn(receive(shared.clone(), connection));
    }
}

async fn receive(shared: std::sync::Weak<Shared>, mut connection: Connection) {
    while let Ok(Some(frame)) = super::framing::read_frame(&mut connection).await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.file(&frame);
    }
}
