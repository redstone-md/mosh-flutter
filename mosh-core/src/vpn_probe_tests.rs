use super::*;
use std::thread::JoinHandle;

const REPLY_WINDOW: Duration = Duration::from_secs(5);

/// A UDP tracker on loopback that answers one `connect`.
fn tracker() -> (SocketAddr, JoinHandle<()>) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("tracker socket");
    let address = socket.local_addr().expect("tracker address");
    let serving = std::thread::spawn(move || {
        let mut request = [0u8; 16];
        let (_, from) = socket.recv_from(&mut request).expect("request");
        let mut reply = [0u8; 16];
        reply[4..8].copy_from_slice(&request[12..]);
        socket.send_to(&reply, from).expect("reply");
    });
    (address, serving)
}

fn no_such_adapter() -> Adapter {
    Adapter {
        name: "mosh-no-such-adapter".into(),
        index: u32::MAX,
    }
}

#[test]
fn only_a_path_cut_at_the_adapter_and_open_in_the_tunnel_is_blocked() {
    assert_eq!(judge(false, true), Probe::Blocked);
    assert_eq!(judge(true, true), Probe::Clear);
    assert_eq!(judge(true, false), Probe::Clear);
    assert_eq!(
        judge(false, false),
        Probe::Unknown,
        "offline proves nothing"
    );
}

#[test]
fn the_request_is_a_tracker_connect_and_only_its_own_reply_counts() {
    let request = connect_request(0xDEAD_BEEF);
    assert_eq!(request[..8], [0, 0, 0x04, 0x17, 0x27, 0x10, 0x19, 0x80]);
    assert_eq!(request[8..12], [0; 4]);
    assert_eq!(request[12..], [0xDE, 0xAD, 0xBE, 0xEF]);

    let mut reply = [0u8; 16];
    reply[4..8].copy_from_slice(&0xDEAD_BEEFu32.to_be_bytes());
    assert!(is_connect_reply(&reply, 0xDEAD_BEEF));
    assert!(!is_connect_reply(&reply, 1), "another exchange's reply");
    assert!(!is_connect_reply(&reply[..15], 0xDEAD_BEEF), "truncated");
    reply[3] = 3;
    assert!(!is_connect_reply(&reply, 0xDEAD_BEEF), "a tracker error");
}

#[test]
fn a_tracker_that_answers_is_heard_on_the_default_route() {
    let (address, serving) = tracker();
    assert!(answers(&[address], None, REPLY_WINDOW));
    serving.join().expect("tracker");
}

/// The kill-switch picture with real sockets: the adapter cannot be used,
/// the default route reaches the tracker.
#[test]
fn an_unusable_adapter_with_a_reachable_tracker_reads_as_blocked() {
    let (address, serving) = tracker();
    let verdict = probe_targets(&[address], &no_such_adapter(), REPLY_WINDOW);
    assert_eq!(verdict, Probe::Blocked);
    serving.join().expect("tracker");
}

#[test]
fn no_tracker_to_ask_is_unknown() {
    assert_eq!(
        probe_targets(&[], &no_such_adapter(), REPLY_WINDOW),
        Probe::Unknown
    );
}

#[test]
fn only_ipv4_addresses_are_asked() {
    assert_eq!(
        resolve(&["127.0.0.1:6969", "[::1]:6969", "not an address"]),
        vec!["127.0.0.1:6969".parse::<SocketAddr>().unwrap()]
    );
}

#[test]
fn the_bound_adapter_is_the_inventory_entry_moss_is_bound_to() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let before = crate::moss_ffi::current_bind_interface();
    let nic = |name: &str, index| NetworkInterfaceInfo {
        name: name.into(),
        description: String::new(),
        index,
        ipv4: None,
        is_loopback: false,
        is_up: true,
        is_virtual: false,
        is_vpn: false,
        is_default_route: false,
    };
    let list = [nic("en0", 14), nic("pdp_ip0", 3)];

    crate::moss_ffi::set_bind_interface(Some("pdp_ip0".into()));
    let bound = Adapter::bound(&list);
    crate::moss_ffi::set_bind_interface(Some("gone0".into()));
    let gone = Adapter::bound(&list);
    crate::moss_ffi::set_bind_interface(None);
    let unbound = Adapter::bound(&list);
    crate::moss_ffi::set_bind_interface(before);

    assert_eq!(
        bound,
        Some(Adapter {
            name: "pdp_ip0".into(),
            index: 3
        })
    );
    assert_eq!(gone, None);
    assert_eq!(unbound, None);
}
