//! The one redial loop behind every outgoing Tor stream: a DM peer's link
//! (`links.rs`) and a contact route's host (`routes.rs`).
//!
//! A connect gets [`CONNECT_TIMEOUT`]: arti can leave one pending for
//! minutes, and a dialer waiting on it never tries again. A failed connect,
//! or a stream that ended, waits a backoff that doubles up to a minute and
//! starts over once a stream carried something, or once the far side was
//! heard another way and so is known to be back.

use std::future::Future;
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::sync::Notify;

use super::network::{Connection, Network, PORT};
use super::Shared;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::onion_address::OnionAddress;

const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(60);

/// How long a connect may take: a cold onion service answers well inside a
/// minute on a working network.
#[cfg(not(test))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// Short enough for a hung connect to be retried within a test's patience.
#[cfg(test)]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// A connection to `host:port` through `network`, given up after
/// [`CONNECT_TIMEOUT`].
pub(super) async fn connect(
    network: &dyn Network,
    host: String,
    port: u16,
) -> Result<Connection, String> {
    tokio::time::timeout(CONNECT_TIMEOUT, network.connect(host, port))
        .await
        .map_err(|_| format!("no answer within {}s", CONNECT_TIMEOUT.as_secs()))?
}

/// Keeps one stream open while `wanted` names an onion to reach and the
/// transport lives: each stream goes to `carry` until it ends. `wanted`
/// returns what `carry` needs along with the onion; None stops the loop.
/// `label` names the dialer in the log. `hurry`, where something hears the
/// host apart from the stream, ends a wait between two connects and starts
/// the backoff over.
pub(super) async fn keep_dialing<T, Carry, Carried>(
    shared: Weak<Shared>,
    label: String,
    mut wanted: impl FnMut(&Shared) -> Option<(OnionAddress, T)>,
    mut carry: Carry,
    hurry: Option<&Notify>,
) where
    Carry: FnMut(Arc<Shared>, T, Connection) -> Carried,
    Carried: Future<Output = ()>,
{
    let mut retry = FIRST_RETRY;
    loop {
        {
            let Some(owner) = shared.upgrade() else {
                return;
            };
            let Some((onion, context)) = wanted(&owner) else {
                return;
            };
            if let Some(network) = owner.network() {
                match connect(&*network, onion.to_string(), PORT).await {
                    Ok(stream) => {
                        retry = FIRST_RETRY;
                        carry(owner, context, stream).await;
                    }
                    Err(error) => dlog::write_repeating(
                        LogLevel::Info,
                        kinds::CONNECT,
                        &label,
                        &format!("tor connect failed: {error}"),
                    ),
                }
            }
        }
        retry = tokio::select! {
            () = tokio::time::sleep(retry) => (retry * 2).min(LAST_RETRY),
            () = hurried(hurry) => FIRST_RETRY,
        };
    }
}

/// Resolves once `hurry` is notified; never without one.
async fn hurried(hurry: Option<&Notify>) {
    match hurry {
        Some(hurry) => hurry.notified().await,
        None => std::future::pending().await,
    }
}
