//! A loopback tunnel through Tor to one fixed address (MOSH-177): how the
//! app's anonymous wakes reach the wake service without showing it this
//! installation's IP address. Dart's HTTP client takes the tunnel as its
//! proxy and keeps TLS end to end with the service; the core only carries
//! the bytes.
//!
//! A tunnel takes one connection on 127.0.0.1 within a short deadline and
//! carries it to the address it was opened for, whatever the client names,
//! so it is not an open proxy. It holds Tor until that connection ends, so
//! a fast-token refill on an installation nothing else needs Tor on brings
//! Tor up for itself and lets it stop after.

use std::future::Future;
use std::sync::Weak;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::runtime::Handle;

use super::engine::Hold;
use super::Shared;

const ACCEPT_DEADLINE: Duration = Duration::from_secs(30);
/// How long opening a tunnel waits for Tor to start: past arti's own start
/// deadline (`service`), which reports a failure first.
pub(super) const START_WAIT: Duration = Duration::from_secs(150);
/// A proxy request head longer than this is not one Dart's client sends.
const HEAD_LIMIT: usize = 8 * 1024;
const HEAD_END: &[u8] = b"\r\n\r\n";

/// Listens on a fresh loopback port for one connection to carry to
/// `host:port` through Tor on `runtime`, keeping `hold` until it ends.
pub(super) fn open(
    runtime: &Handle,
    shared: Weak<Shared>,
    (host, port): (String, u16),
    hold: Hold,
) -> Result<u16, String> {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|error| error.to_string())?;
    let local = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    runtime.spawn(async move {
        let _hold = hold;
        serve(listener, async move {
            let network = shared
                .upgrade()
                .and_then(|shared| shared.network())
                .ok_or("tor is not running")?;
            super::dialing::connect(&*network, host, port).await
        })
        .await;
    });
    Ok(local)
}

/// Takes the tunnel's one connection and relays it.
pub(super) async fn serve<T, F>(listener: std::net::TcpListener, remote: F)
where
    T: AsyncRead + AsyncWrite + Unpin,
    F: Future<Output = Result<T, String>>,
{
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let Ok(Ok((local, _))) = tokio::time::timeout(ACCEPT_DEADLINE, listener.accept()).await else {
        return;
    };
    drop(listener);
    let _ = relay(local, remote).await;
}

/// Answers the client's proxy request and carries the connection to
/// `remote`. A CONNECT is answered by the proxy and the bytes after it are
/// the client's own (TLS); a plain HTTP request goes on as it came.
pub(super) async fn relay<L, T, F>(mut local: L, remote: F) -> Result<(), String>
where
    L: AsyncRead + AsyncWrite + Unpin,
    T: AsyncRead + AsyncWrite + Unpin,
    F: Future<Output = Result<T, String>>,
{
    let (head, end) = read_head(&mut local).await?;
    let mut remote = match remote.await {
        Ok(remote) => remote,
        Err(error) => {
            let _ = local.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
            return Err(error);
        }
    };
    let ahead = if head.starts_with(b"CONNECT ") {
        local
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .map_err(|error| error.to_string())?;
        &head[end..]
    } else {
        &head[..]
    };
    remote
        .write_all(ahead)
        .await
        .map_err(|error| error.to_string())?;
    tokio::io::copy_bidirectional(&mut local, &mut remote)
        .await
        .map(drop)
        .map_err(|error| error.to_string())
}

/// What the client wrote up to the end of its request head, and where the
/// head ends in it.
async fn read_head<L: AsyncRead + Unpin>(local: &mut L) -> Result<(Vec<u8>, usize), String> {
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        if let Some(at) = head
            .windows(HEAD_END.len())
            .position(|window| window == HEAD_END)
        {
            return Ok((head, at + HEAD_END.len()));
        }
        if head.len() > HEAD_LIMIT {
            return Err("proxy request head too long".to_string());
        }
        let read = local
            .read(&mut chunk)
            .await
            .map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("closed before the request head ended".to_string());
        }
        head.extend_from_slice(&chunk[..read]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    async fn read_some(stream: &mut (impl AsyncRead + Unpin), length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        stream.read_exact(&mut bytes).await.unwrap();
        bytes
    }

    // Dart's client asks for a CONNECT and then speaks TLS: the proxy answers
    // the CONNECT itself, and only the client's own bytes reach the service.
    #[test]
    fn a_connect_is_answered_here_and_only_what_follows_reaches_the_service() {
        block_on(async {
            let (mut client, local) = duplex(4096);
            let (service, mut far) = duplex(4096);
            let relayed = tokio::spawn(relay(local, async { Ok(service) }));
            client
                .write_all(
                    b"CONNECT wake.example:443 HTTP/1.1\r\nHost: wake.example:443\r\n\r\nhello",
                )
                .await
                .unwrap();
            let answer = b"HTTP/1.1 200 Connection established\r\n\r\n";
            assert_eq!(read_some(&mut client, answer.len()).await, answer);
            assert_eq!(read_some(&mut far, 5).await, b"hello");
            far.write_all(b"reply").await.unwrap();
            assert_eq!(read_some(&mut client, 5).await, b"reply");
            drop((client, far));
            relayed.await.unwrap().unwrap();
        });
    }

    #[test]
    fn without_tor_the_client_hears_a_bad_gateway() {
        let answer = block_on(async {
            let (mut client, local) = duplex(4096);
            let relayed = tokio::spawn(relay(local, async {
                Err::<tokio::io::DuplexStream, _>("tor is not running".to_string())
            }));
            client
                .write_all(b"CONNECT wake.example:443 HTTP/1.1\r\n\r\n")
                .await
                .unwrap();
            assert!(relayed.await.unwrap().is_err());
            let mut answer = Vec::new();
            client.read_to_end(&mut answer).await.unwrap();
            answer
        });
        assert!(answer.starts_with(b"HTTP/1.1 502"));
    }
}
