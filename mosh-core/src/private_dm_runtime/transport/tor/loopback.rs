//! A stand-in for Tor in debug test runs, chosen with
//! `MOSH_TEST_TOR=loopback`. Real-process scenarios cannot reach the live
//! Tor network, so every hosted .onion becomes a listener on 127.0.0.1, and
//! a directory all processes of a scenario share (`MOSH_TEST_ONION_DIR`)
//! names each .onion's port. The process that hosted an onion last owns it,
//! as the latest descriptor does on Tor. Nothing leaves loopback, and there
//! is no way out to the clearnet: the wake tunnel finds no address.
//!
//! Release builds do not contain this module.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::StreamExt as _;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tor_hsservice::HsNickname;

use super::engine::Launch;
use super::keys::Keys;
use super::network::{go_online, Connection, Hosted, Network};
use super::{TorDirs, TorPhase, TorStatus};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

/// The stand-in launch, when the environment asks for it.
pub(super) fn requested() -> Option<Launch> {
    if std::env::var("MOSH_TEST_TOR").as_deref() != Ok("loopback") {
        return None;
    }
    let onions = std::env::var_os("MOSH_TEST_ONION_DIR").map_or_else(
        || std::env::temp_dir().join("mosh-test-onions"),
        PathBuf::from,
    );
    Some(Arc::new(move |shared, dirs, runtime| {
        let network = Arc::new(Loopback {
            onions: onions.clone(),
            dirs,
        });
        runtime.spawn(async move {
            match go_online(&shared, network) {
                Ok(dm) => {
                    shared.set_status(TorStatus::of(TorPhase::Running));
                    let _dm = dm;
                    std::future::pending::<()>().await;
                }
                Err(reason) => {
                    dlog::write(LogLevel::Error, kinds::CONNECT, "tor loopback", &reason);
                    shared.set_status(TorStatus::failed(reason));
                }
            }
        });
    }))
}

struct Loopback {
    onions: PathBuf,
    dirs: TorDirs,
}

impl Network for Loopback {
    fn connect(&self, host: String, _port: u16) -> BoxFuture<'static, Result<Connection, String>> {
        let entry = self.onions.join(&host);
        Box::pin(async move {
            let named = std::fs::read_to_string(&entry)
                .map_err(|_| format!("nobody hosts {host} on loopback"))?;
            let port: u16 = named.trim().parse().map_err(|_| "a broken onion entry")?;
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .map_err(|error| error.to_string())?;
            Ok(Box::new(stream) as Connection)
        })
    }

    fn host(&self, name: &HsNickname) -> Result<Hosted, String> {
        let onion = Keys::open(&self.dirs)?.onion_or_new(name)?;
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .and_then(TcpListener::from_std)
            .map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let entry = Entry::publish(self.onions.join(onion.to_string()), port)?;
        let (stop, stopped) = oneshot::channel::<()>();
        let incoming =
            futures::stream::unfold((listener, stopped), |(listener, mut stopped)| async move {
                tokio::select! {
                    _ = &mut stopped => None,
                    accepted = listener.accept() => {
                        let (stream, _) = accepted.ok()?;
                        Some((Box::new(stream) as Connection, (listener, stopped)))
                    }
                }
            });
        Ok(Hosted {
            service: Box::new((entry, stop)),
            incoming: incoming.boxed(),
        })
    }
}

/// An onion's entry in the shared directory: its listener's port. Dropping
/// it withdraws the entry, unless another host has taken the onion since.
struct Entry {
    path: PathBuf,
    port: String,
}

impl Entry {
    fn publish(path: PathBuf, port: u16) -> Result<Self, String> {
        let port = port.to_string();
        let written = path.with_extension(format!("{port}.tmp"));
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&written, &port))
            .and_then(|()| std::fs::rename(&written, &path))
            .map_err(|error| error.to_string())?;
        Ok(Self { path, port })
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.path).is_ok_and(|named| named == self.port) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
