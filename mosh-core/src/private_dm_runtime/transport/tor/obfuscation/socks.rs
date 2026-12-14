//! The SOCKS5 side of a pluggable transport, as arti speaks it to an
//! unmanaged transport (pt-spec, "Pluggable Transport Client Per-Connection
//! Arguments"): the bridge line's settings arrive as the username and
//! password, the bridge's address as the CONNECT target.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

const VERSION: u8 = 5;
const NO_AUTH: u8 = 0;
const PASSWORD: u8 = 2;
const NO_METHOD: u8 = 0xff;
const CONNECT: u8 = 1;
const GENERAL_FAILURE: u8 = 1;

/// Where arti asks the transport to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    Ip(IpAddr, u16),
    Host(String, u16),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Request {
    /// `key=value;key=value`, empty when the bridge line has none.
    pub settings: String,
    pub target: Target,
}

fn bad(reason: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, reason.to_string())
}

/// Reads arti's request. Nothing is answered about the CONNECT itself:
/// [`answer`] does, once the bridge is reached or not.
pub(super) async fn accept<S>(app: &mut S) -> std::io::Result<Request>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let settings = authenticate(app).await?;
    let mut head = [0u8; 4];
    app.read_exact(&mut head).await?;
    if head[0] != VERSION || head[1] != CONNECT {
        return Err(bad("not a SOCKS5 CONNECT"));
    }
    let target = match head[3] {
        1 => {
            let mut ip = [0u8; 4];
            app.read_exact(&mut ip).await?;
            Target::Ip(IpAddr::V4(Ipv4Addr::from(ip)), app.read_u16().await?)
        }
        4 => {
            let mut ip = [0u8; 16];
            app.read_exact(&mut ip).await?;
            Target::Ip(IpAddr::V6(Ipv6Addr::from(ip)), app.read_u16().await?)
        }
        3 => {
            let host = String::from_utf8(counted(app).await?).map_err(|_| bad("host name"))?;
            Target::Host(host, app.read_u16().await?)
        }
        _ => return Err(bad("address type")),
    };
    Ok(Request { settings, target })
}

/// The method negotiation and, when arti has settings to pass, the
/// username and password that carry them.
async fn authenticate<S>(app: &mut S) -> std::io::Result<String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if app.read_u8().await? != VERSION {
        return Err(bad("not SOCKS5"));
    }
    let methods = counted(app).await?;
    if !methods.contains(&PASSWORD) {
        let method = if methods.contains(&NO_AUTH) {
            NO_AUTH
        } else {
            NO_METHOD
        };
        app.write_all(&[VERSION, method]).await?;
        return match method {
            NO_AUTH => Ok(String::new()),
            _ => Err(bad("no usable authentication method")),
        };
    }
    app.write_all(&[VERSION, PASSWORD]).await?;
    if app.read_u8().await? != 1 {
        return Err(bad("authentication version"));
    }
    let mut settings = counted(app).await?;
    let password = counted(app).await?;
    // A single NUL stands for "no second half" (pt-spec).
    if password != [0] {
        settings.extend(password);
    }
    app.write_all(&[1, 0]).await?;
    String::from_utf8(settings).map_err(|_| bad("settings"))
}

/// A field that starts with its length in one byte.
async fn counted<S: AsyncRead + Unpin>(app: &mut S) -> std::io::Result<Vec<u8>> {
    let mut field = vec![0u8; usize::from(app.read_u8().await?)];
    app.read_exact(&mut field).await?;
    Ok(field)
}

/// Tells arti whether the bridge was reached. After a yes the connection
/// carries the bridge's bytes.
pub(super) async fn answer<S: AsyncWrite + Unpin>(
    app: &mut S,
    reached: bool,
) -> std::io::Result<()> {
    let reply = if reached { 0 } else { GENERAL_FAILURE };
    app.write_all(&[VERSION, reply, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
}
