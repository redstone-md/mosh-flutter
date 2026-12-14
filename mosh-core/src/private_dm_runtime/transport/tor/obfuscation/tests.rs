use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;

/// A loopback server that hands each connection to `bridge`.
async fn server<F, Fut>(bridge: F) -> SocketAddr
where
    F: Fn(TcpStream) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(bridge(stream));
        }
    });
    at
}

async fn echo(mut stream: impl AsyncRead + AsyncWrite + Unpin) {
    let mut bytes = [0u8; 256];
    while let Ok(read) = stream.read(&mut bytes).await {
        if read == 0 || stream.write_all(&bytes[..read]).await.is_err() {
            break;
        }
        let _ = stream.flush().await;
    }
}

const WORD: &str = "mosh-gate=the-word-arti-was-given";

fn port(transport: Transport) -> SocketAddr {
    let gate = Gate("the-word-arti-was-given".to_string());
    listen(&Handle::current(), &[transport], &gate).unwrap()[0].1
}

/// What arti sends a transport it did not start: the settings as the
/// username, the bridge as the target. Gives the connection and whether
/// the transport said the bridge was reached.
async fn ask(port: SocketAddr, settings: &str, bridge: SocketAddr) -> (TcpStream, bool) {
    let mut app = TcpStream::connect(port).await.unwrap();
    app.write_all(&[5, 1, 2]).await.unwrap();
    let mut method = [0u8; 2];
    app.read_exact(&mut method).await.unwrap();
    assert_eq!(method, [5, 2]);

    let mut auth = vec![1, settings.len() as u8];
    auth.extend(settings.as_bytes());
    auth.extend([1, 0]);
    app.write_all(&auth).await.unwrap();
    app.read_exact(&mut method).await.unwrap();
    assert_eq!(method, [1, 0]);

    let std::net::IpAddr::V4(ip) = bridge.ip() else {
        panic!("loopback is IPv4 here");
    };
    let mut connect = vec![5, 1, 0, 1];
    connect.extend(ip.octets());
    connect.extend(bridge.port().to_be_bytes());
    app.write_all(&connect).await.unwrap();
    let mut reply = [0u8; 10];
    app.read_exact(&mut reply).await.unwrap();
    (app, reply[1] == 0)
}

async fn echoed(app: &mut TcpStream, sent: &[u8]) -> Vec<u8> {
    app.write_all(sent).await.unwrap();
    let mut back = vec![0u8; sent.len()];
    app.read_exact(&mut back).await.unwrap();
    back
}

#[tokio::test]
async fn bytes_reach_an_obfs4_bridge_and_come_back() {
    let bridge = obfs4::Server::getrandom();
    let settings = format!("{};{WORD}", bridge.client_params().as_opts());
    let at = server(move |stream| {
        let bridge = bridge.clone();
        async move {
            if let Ok(stream) = bridge.wrap(stream).await {
                echo(stream).await;
            }
        }
    })
    .await;

    let (mut app, reached) = ask(port(Transport::Obfs4), &settings, at).await;
    assert!(reached);
    assert_eq!(echoed(&mut app, b"a tor cell").await, b"a tor cell");
}

// An obfs4 bridge answers nothing to a client without its key, so here
// the address simply hangs up.
#[tokio::test]
async fn an_address_that_is_no_obfs4_bridge_is_not_reached() {
    let other = obfs4::Server::getrandom().client_params().as_opts();
    let settings = format!("{other};{WORD}");
    let at = server(|stream| async move { drop(stream) }).await;

    let (_, reached) = ask(port(Transport::Obfs4), &settings, at).await;
    assert!(!reached);
}

/// A webtunnel bridge: an HTTP upgrade on its secret path, then raw bytes.
async fn webtunnel_bridge(mut stream: TcpStream) {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        match stream.read_u8().await {
            Ok(byte) => request.push(byte),
            Err(_) => return,
        }
    }
    let known = request.starts_with(b"GET /secret-path HTTP/1.1\r\n");
    let reply: &[u8] = if known {
        b"HTTP/1.1 101 Switching Protocols\r\nConnection: upgrade\r\nUpgrade: websocket\r\n\r\n"
    } else {
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
    };
    if stream.write_all(reply).await.is_ok() && known {
        echo(stream).await;
    }
}

#[tokio::test]
async fn bytes_reach_a_webtunnel_bridge_by_its_url_and_come_back() {
    let at = server(webtunnel_bridge).await;
    // The address in a webtunnel line is a placeholder nothing listens on.
    let placeholder = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
    let port = port(Transport::Webtunnel);

    let settings = format!("url=http://{at}/secret-path;ver=0.0.3;{WORD}");
    let (mut app, reached) = ask(port, &settings, placeholder).await;
    assert!(reached);
    assert_eq!(echoed(&mut app, b"a tor cell").await, b"a tor cell");

    let wrong = format!("url=http://{at}/guessed;{WORD}");
    assert!(!ask(port, &wrong, placeholder).await.1);
}

#[tokio::test]
async fn a_request_without_bridge_settings_is_refused() {
    let at = server(|_| async {}).await;
    assert!(!ask(port(Transport::Obfs4), WORD, at).await.1);
}

// Any program on the device can connect to a loopback port. One that does
// not have the word Tor was given gets nothing carried anywhere, whatever
// bridge it names.
#[tokio::test]
async fn a_program_that_is_not_tor_reaches_nothing_through_the_ports() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let reached = std::sync::Arc::new(AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&reached);
    let at = server(move |stream| {
        seen.store(true, Ordering::SeqCst);
        webtunnel_bridge(stream)
    })
    .await;
    let nowhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
    let port = port(Transport::Webtunnel);

    let url = format!("url=http://{at}/secret-path");
    assert!(!ask(port, &url, nowhere).await.1);
    let guessed = format!("{url};mosh-gate=a-guess");
    assert!(!ask(port, &guessed, nowhere).await.1);
    assert!(!reached.load(Ordering::SeqCst));
}

// No broker is asked: a setting the client cannot read turns the
// connection away before it reaches for the network, and so does a caller
// without Tor's word.
#[tokio::test]
async fn the_snowflake_library_serves_one_port_for_tor_alone() {
    let port = port(Transport::Snowflake);
    assert_eq!(port, self::port(Transport::Snowflake), "started once");

    let nowhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
    let unreadable = format!("url=https://broker.example/;max=many;{WORD}");
    assert!(!ask(port, &unreadable, nowhere).await.1);
    assert!(!ask(port, "url=https://broker.example/", nowhere).await.1);
}
