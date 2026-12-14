//! obfs4, webtunnel and Snowflake inside the process: the pluggable
//! transports that hide Tor from a network that blocks it.
//!
//! A phone cannot start a transport binary, so the transports are libraries
//! here, and arti reaches them the way it reaches any transport it did not
//! start itself: a SOCKS5 port per transport on loopback. A connection to a
//! port is one connection to a bridge. obfs4 and webtunnel are Rust and
//! their ports are served here; Snowflake serves its own (`snowflake`).

mod snowflake;
mod socks;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use ptrs::args::Args;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;

use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use socks::Target;

/// arti's request and the TCP connection to the bridge, each.
const STEP: Duration = Duration::from_secs(30);

/// The bridge setting that carries the [`Gate`]'s word.
const GATE_SETTING: &str = "mosh-gate";

/// What tells arti's connections from any other program's on the device:
/// a word made up at each start of Tor, which arti sends with every
/// bridge's settings. Without it the ports would carry anyone's bytes to
/// any address or URL a caller names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Gate(String);

impl Gate {
    pub(super) fn new() -> Self {
        Self(format!("{:032x}", rand::random::<u128>()))
    }

    /// The setting to add to every bridge reached through a transport.
    pub(super) fn setting(&self) -> (&'static str, &str) {
        (GATE_SETTING, &self.0)
    }

    /// How many bytes the setting takes among a bridge's settings, which
    /// SOCKS5 holds to [`SETTINGS_LIMIT`] in all.
    pub(super) const LENGTH: usize = GATE_SETTING.len() + 1 + 32 + 1;

    fn opens(&self, args: &Args) -> bool {
        args.retrieve(GATE_SETTING).as_deref() == Some(self.0.as_str())
    }
}

/// The settings of one bridge, encoded, fit a SOCKS5 username and password.
pub(super) const SETTINGS_LIMIT: usize = 255 * 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transport {
    Obfs4,
    Webtunnel,
    Snowflake,
}

impl Transport {
    pub(super) const ALL: [Transport; 3] =
        [Transport::Obfs4, Transport::Webtunnel, Transport::Snowflake];

    /// The name a bridge line and arti's config use.
    pub(super) fn name(self) -> &'static str {
        match self {
            Transport::Obfs4 => "obfs4",
            Transport::Webtunnel => "webtunnel",
            Transport::Snowflake => "snowflake",
        }
    }

    /// The transport a bridge line names, if it is one of ours.
    pub(super) fn named(name: &str) -> Option<Transport> {
        Transport::ALL
            .into_iter()
            .find(|known| known.name() == name)
    }

    /// Whether this build can speak it: Snowflake is a library that a
    /// platform may not ship yet.
    pub(super) fn available(self) -> bool {
        self != Transport::Snowflake || snowflake::available()
    }
}

/// The loopback port of each of `transports`. The ports served here are
/// on `handle`'s runtime and close with it. Only connections that carry
/// `gate`'s word are taken.
pub(super) fn listen(
    handle: &Handle,
    transports: &[Transport],
    gate: &Gate,
) -> Result<Vec<(Transport, SocketAddr)>, String> {
    let port = |transport| match transport {
        Transport::Snowflake => snowflake::port(gate.setting().1),
        served => serve_on(handle, served, gate.clone()).map_err(text),
    };
    transports
        .iter()
        .map(|transport| Ok((*transport, port(*transport)?)))
        .collect()
}

fn serve_on(handle: &Handle, transport: Transport, gate: Gate) -> std::io::Result<SocketAddr> {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?;
    handle.spawn(serve(listener, transport, gate));
    Ok(port)
}

async fn serve(listener: std::net::TcpListener, transport: Transport, gate: Gate) {
    let Ok(listener) = TcpListener::from_std(listener) else {
        return;
    };
    while let Ok((app, _)) = listener.accept().await {
        let gate = gate.clone();
        tokio::spawn(async move {
            if let Err(reason) = carry(app, transport, &gate).await {
                dlog::write_repeating(
                    LogLevel::Warn,
                    kinds::CONNECT,
                    "tor bridge",
                    &format!("{}: {reason}", transport.name()),
                );
            }
        });
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// One of arti's connections, carried to its bridge.
async fn carry(mut app: TcpStream, transport: Transport, gate: &Gate) -> Result<(), String> {
    let request = tokio::time::timeout(STEP, socks::accept(&mut app))
        .await
        .map_err(|_| "no request".to_string())?
        .map_err(text)?;
    let reached = match Args::parse_client_parameters(&request.settings) {
        Ok(args) if !gate.opens(&args) => Err("a request that is not Tor's".to_string()),
        Ok(args) => match transport {
            Transport::Obfs4 => obfs4_bridge(&args, &request.target).await,
            Transport::Webtunnel => webtunnel_bridge(&args).await,
            Transport::Snowflake => Err("snowflake serves its own port".to_string()),
        },
        Err(error) => Err(text(error)),
    };
    let _ = socks::answer(&mut app, reached.is_ok()).await;
    let mut bridge = reached?;
    // Either side closing ends the connection; arti opens another.
    let _ = tokio::io::copy_bidirectional(&mut app, &mut bridge).await;
    Ok(())
}

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}
type Bridge = Box<dyn Stream>;

async fn obfs4_bridge(args: &Args, target: &Target) -> Result<Bridge, String> {
    let mut builder = obfs4::ClientBuilder::default();
    <obfs4::ClientBuilder as ptrs::ClientBuilder<TcpStream>>::options(&mut builder, args)
        .map_err(text)?;
    let stream = dial(target).await?;
    let stream = builder.build().wrap(stream).await.map_err(text)?;
    Ok(Box::new(stream))
}

/// A webtunnel bridge is found by its `url=`: the address in its bridge
/// line is a placeholder and is not dialed.
async fn webtunnel_bridge(args: &Args) -> Result<Bridge, String> {
    let mut builder = webtunnel::WebTunnelBuilder::default();
    <webtunnel::WebTunnelBuilder as ptrs::ClientBuilder<TcpStream>>::options(&mut builder, args)
        .map_err(text)?;
    let client = <webtunnel::WebTunnelBuilder as ptrs::ClientBuilder<TcpStream>>::build(&builder);
    let stream = client.connect_url().await.map_err(text)?;
    Ok(Box::new(stream))
}

async fn dial(target: &Target) -> Result<TcpStream, String> {
    let connecting = async {
        match target {
            Target::Ip(ip, port) => TcpStream::connect((*ip, *port)).await,
            Target::Host(host, port) => TcpStream::connect((host.as_str(), *port)).await,
        }
    };
    tokio::time::timeout(STEP, connecting)
        .await
        .map_err(|_| "the bridge did not answer".to_string())?
        .map_err(text)
}

#[cfg(test)]
mod tests;
