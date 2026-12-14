use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::super::engine::Launch;
use super::super::TorPhase;
use super::*;
use crate::private_dm_runtime::transport::DmTransport;
use crate::test_temp_directory::TempDirectory;

// Made up, in the shape bridges.torproject.org hands out.
const OBFS4: &str = "obfs4 192.0.2.55:38114 316E643333645F6D79216558614D3931657A5F5F \
    cert=YXJlIGZyZXF1ZW50bHkgZnVsbCBvZiBsaXR0bGUgbWVzc2FnZXMgeW91IGNhbiBmaW5kLg iat-mode=0";
const WEBTUNNEL: &str = "webtunnel [2001:db8:9f3a:1c2d:5e6f:7a8b:9c0d:1e2f]:443 \
    0BAC39417268B96B9F514E7F63FA6FBA1A788955 url=https://bridge.example/Xq3 ver=0.0.3";
const PLAIN: &str = "192.0.2.83:80 0BAC39417268B96B9F514EF763FA6FBA1A788956";
const MEEK: &str = "meek_lite 192.0.2.18:80 BE776A53492E1E044A26F17306E1BC46A55A1625";
// Made up, in the shape Tor Browser's built-in Snowflake bridge has.
const SNOWFLAKE: &str = "snowflake 192.0.2.3:80 2B280B23E1107BB62ABFC40DDCC8824814F80A72 \
    fingerprint=2B280B23E1107BB62ABFC40DDCC8824814F80A72 url=https://broker.example/ \
    fronts=front.example ice=stun:stun.example:3478 utls-imitate=hellorandomizedalpn";

fn transport(dir: &TempDirectory) -> (Arc<TorDmTransport>, Arc<AtomicUsize>) {
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&starts);
    let launch: Launch = Arc::new(move |_, _, _| {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let tor = TorDmTransport::with_launch(TorDirs::under(dir.path()), launch);
    (tor, starts)
}

#[test]
fn pasted_text_is_read_a_bridge_per_line() {
    let pasted = format!("Bridge {OBFS4}\n\n  {WEBTUNNEL}  \r\n{PLAIN}\n");
    let lines = checked(&pasted).unwrap();
    assert_eq!(
        lines,
        [format!("Bridge {OBFS4}").as_str(), WEBTUNNEL, PLAIN]
    );
    assert_eq!(checked("  \n").unwrap(), Vec::<String>::new());
}

#[test]
fn a_line_that_cannot_be_used_refuses_the_text_and_is_named() {
    let unknown = checked(&format!("{PLAIN}\n\n{MEEK}")).unwrap_err();
    assert_eq!(unknown, "line 2: meek_lite bridges are not supported");
    assert!(checked("hello there").unwrap_err().starts_with("line 1: "));
}

#[test]
fn saved_bridges_are_kept_and_refused_ones_change_nothing() {
    let dir = TempDirectory::new("mosh-tor-bridges-saved");
    let (tor, _) = transport(&dir);
    assert_eq!(tor.bridges().unwrap(), Vec::<String>::new());

    tor.set_bridges(&format!("{OBFS4}\n{WEBTUNNEL}")).unwrap();
    assert!(tor.set_bridges(MEEK).is_err());

    let (again, _) = transport(&dir);
    assert_eq!(again.bridges().unwrap(), [OBFS4, WEBTUNNEL]);
    again.set_bridges("").unwrap();
    assert_eq!(again.bridges().unwrap(), Vec::<String>::new());
}

#[test]
fn a_running_tor_restarts_to_take_new_bridges_and_an_idle_one_stays_down() {
    let dir = TempDirectory::new("mosh-tor-bridges-restart");
    let (tor, starts) = transport(&dir);
    tor.set_bridges(PLAIN).unwrap();
    assert_eq!(starts.load(Ordering::SeqCst), 0);

    tor.demand();
    tor.set_bridges(OBFS4).unwrap();
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert_eq!(tor.status().phase, TorPhase::Starting);
}

#[tokio::test]
async fn tor_is_entered_through_the_saved_bridges_and_their_transports() {
    let dir = TempDirectory::new("mosh-tor-bridges-config");
    let (tor, _) = transport(&dir);
    let dirs = TorDirs::under(dir.path());
    let open = config(&dirs, &Handle::current()).unwrap();
    assert!(!format!("{open:?}").contains("192.0.2.55"));

    tor.set_bridges(&format!("{OBFS4}\n{WEBTUNNEL}")).unwrap();
    let bridged = format!("{:?}", config(&dirs, &Handle::current()).unwrap());
    assert!(bridged.contains("192.0.2.55:38114"), "{bridged}");
    assert!(bridged.contains("bridge.example"), "{bridged}");
    assert_eq!(bridged.matches("proxy_addr: Some(127.0.0.1:").count(), 2);
}

// A damaged file read as "no bridges" would enter Tor openly on a network
// the user hides Tor from.
#[tokio::test]
async fn bridges_that_cannot_be_read_keep_tor_from_starting_openly() {
    let dir = TempDirectory::new("mosh-tor-bridges-damaged");
    let dirs = TorDirs::under(dir.path());
    std::fs::create_dir_all(super::dir(&dirs)).unwrap();
    std::fs::write(super::dir(&dirs).join(FILE_NAME), b"{\"lines\": [").unwrap();

    let refused = config(&dirs, &Handle::current()).unwrap_err();
    assert!(refused.starts_with("the saved bridges cannot be read"));
}

// Snowflake is Tor's Go client in a library of its own
// (scripts/snowflake-prepare.mjs), loaded here beside Moss's.
#[tokio::test]
async fn a_snowflake_bridge_is_entered_through_the_snowflake_library() {
    let dir = TempDirectory::new("mosh-tor-bridges-snowflake");
    let (tor, _) = transport(&dir);
    tor.set_bridges(SNOWFLAKE).unwrap();

    let bridged = config(&TorDirs::under(dir.path()), &Handle::current()).unwrap();
    let bridged = format!("{bridged:?}");
    assert!(bridged.contains("broker.example"), "{bridged}");
    assert_eq!(bridged.matches("proxy_addr: Some(127.0.0.1:").count(), 1);
    assert_eq!(bridged.matches("mosh-gate").count(), 1);
}

// SOCKS5 gives a bridge's settings 510 bytes, and Tor adds its own word.
#[test]
fn a_bridge_whose_settings_would_not_reach_its_transport_is_refused() {
    let long = format!("{WEBTUNNEL} servername={}", "a".repeat(450));
    assert_eq!(
        checked(&long).unwrap_err(),
        "line 1: the bridge's settings are too long"
    );
}

// Regression: the ports carried any caller's bytes to any bridge or URL.
#[tokio::test]
async fn tor_gives_every_obfuscated_bridge_the_word_its_ports_ask_for() {
    let dir = TempDirectory::new("mosh-tor-bridges-gate");
    let (tor, _) = transport(&dir);
    tor.set_bridges(&format!("{OBFS4}\n{WEBTUNNEL}\n{PLAIN}"))
        .unwrap();

    let bridged = config(&TorDirs::under(dir.path()), &Handle::current()).unwrap();
    assert_eq!(format!("{bridged:?}").matches("mosh-gate").count(), 2);
}

#[test]
fn the_transports_of_this_build_are_named_for_the_settings_screen() {
    assert_eq!(transports(), ["obfs4", "webtunnel", "snowflake"]);
}
