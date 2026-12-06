//! The tunnel Dart takes to the wake service for a fast-token refill or an
//! anonymous wake (MOSH-177, MOSH-180) brings Tor up for itself on an
//! installation nothing else needs Tor on, and lets it stop once its one
//! connection ends. Tor runs on its loopback stand-in
//! (`MOSH_TEST_TOR=loopback`), where the wake service's host is a listener
//! named in the scenario's onion directory.
#[path = "support/temp_directory.rs"]
mod temp_directory;

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use mosh_core::api::anonymity::tor_status;
use mosh_core::api::shared_runtime::set_app_data_dir;
use mosh_core::api::wake::{set_wake_service, wake_tunnel};
use mosh_core::private_dm_runtime::TorPhase;
use temp_directory::TempDirectory;

const SERVICE: &str = "wake.test";

#[test]
fn a_tunnel_brings_tor_up_for_itself_and_lets_it_go_after() {
    let home = TempDirectory::new("mosh-wake-tunnel");
    let onions = home.path().join("onions");
    std::fs::create_dir(&onions).unwrap();
    std::env::set_var("MOSH_TEST_TOR", "loopback");
    std::env::set_var("MOSH_TEST_ONION_DIR", &onions);
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = service.local_addr().unwrap().port();
    std::fs::write(onions.join(SERVICE), port.to_string()).unwrap();
    set_app_data_dir(home.path().to_string_lossy().into_owned()).unwrap();
    set_wake_service(format!("https://{SERVICE}"));
    assert_eq!(tor_status().phase, TorPhase::Idle, "nothing needs Tor yet");

    let tunnel = wake_tunnel().expect("Tor comes up for the tunnel");
    assert_eq!(tor_status().phase, TorPhase::Running);
    let mut client = std::net::TcpStream::connect(("127.0.0.1", tunnel)).unwrap();
    client
        .write_all(format!("CONNECT {SERVICE}:443 HTTP/1.1\r\n\r\nhello").as_bytes())
        .unwrap();
    let mut answer = [0; 12];
    client.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 200");
    let (mut far, _) = service.accept().unwrap();
    let mut hello = [0; 5];
    far.read_exact(&mut hello).unwrap();
    assert_eq!(&hello, b"hello");

    drop((client, far));
    let deadline = Instant::now() + Duration::from_secs(10);
    while tor_status().phase != TorPhase::Idle {
        assert!(Instant::now() < deadline, "Tor still runs after the tunnel");
        // test-policy: wait MOSH-173 -- the tunnel ends on Tor's own runtime once both sides close
        std::thread::sleep(Duration::from_millis(20));
    }
}
