use super::*;

fn nic(name: &str, ipv4: Option<&str>) -> NetworkInterfaceInfo {
    NetworkInterfaceInfo {
        name: name.into(),
        description: String::new(),
        index: 1,
        ipv4: ipv4.map(str::to_string),
        is_loopback: false,
        is_up: true,
        is_virtual: false,
        is_vpn: false,
        is_default_route: false,
    }
}

fn tunnel(name: &str) -> NetworkInterfaceInfo {
    NetworkInterfaceInfo {
        is_virtual: true,
        is_vpn: true,
        is_default_route: true,
        ..nic(name, Some("10.8.0.2"))
    }
}

fn consent(name: &str) -> VpnBypassConsent {
    VpnBypassConsent {
        interface: name.into(),
        index: 1,
    }
}

fn followed(interfaces: &[NetworkInterfaceInfo]) -> Option<&str> {
    follow(interfaces).map(|iface| iface.name.as_str())
}

#[test]
fn under_a_vpn_wifi_is_preferred_to_cellular() {
    let list = [
        nic("pdp_ip0", Some("10.42.7.9")),
        tunnel("utun4"),
        nic("en0", Some("192.168.1.23")),
    ];
    assert_eq!(followed(&list), Some("en0"));
}

/// The field failure this module exists for: consent was given on Wi-Fi,
/// the phone walked out of range, and Moss stayed bound to a dead radio.
#[test]
fn leaving_wifi_moves_the_bypass_to_cellular() {
    let list = [
        nic("en0", None),
        nic("pdp_ip0", Some("10.42.7.9")),
        tunnel("utun4"),
    ];
    assert_eq!(
        next_binding(Some(&consent("en0")), &list, Some("en0")),
        Some(Some("pdp_ip0".into()))
    );
    assert_eq!(
        binding(&consent("en0"), &list, BindingPolicy::Follow).as_deref(),
        Some("pdp_ip0")
    );
}

#[test]
fn returning_to_wifi_moves_the_bypass_back() {
    let list = [
        nic("en0", Some("192.168.1.23")),
        nic("pdp_ip0", Some("10.42.7.9")),
        tunnel("utun4"),
    ];
    assert_eq!(
        next_binding(Some(&consent("en0")), &list, Some("pdp_ip0")),
        Some(Some("en0".into()))
    );
}

/// With no tunnel the OS has picked its own route; binding elsewhere
/// would spend cellular data behind the user's back.
#[test]
fn without_a_vpn_the_default_route_wins() {
    let mut cellular = nic("pdp_ip0", Some("10.42.7.9"));
    cellular.is_default_route = true;
    let list = [nic("en2", Some("192.168.2.5")), cellular];
    assert_eq!(followed(&list), Some("pdp_ip0"));
}

#[test]
fn tunnels_self_assigned_and_addressless_interfaces_are_never_followed() {
    let mut loopback = nic("lo0", Some("127.0.0.1"));
    loopback.is_loopback = true;
    let mut down = nic("en3", Some("192.168.3.4"));
    down.is_up = false;
    let list = [
        tunnel("utun4"),
        nic("en0", Some("169.254.10.2")),
        nic("en1", None),
        nic("en2", Some("")),
        loopback,
        down,
    ];
    assert_eq!(followed(&list), None);
}

#[test]
fn a_settled_binding_is_left_alone() {
    let list = [nic("en0", Some("192.168.1.23")), tunnel("utun4")];
    assert_eq!(
        next_binding(Some(&consent("en0")), &list, Some("en0")),
        None
    );
    assert_eq!(next_binding(None, &list, None), None);
}

#[test]
fn consent_given_while_running_binds_without_a_restart() {
    let list = [nic("en0", Some("192.168.1.23")), tunnel("utun4")];
    assert_eq!(
        next_binding(Some(&consent("en0")), &list, None),
        Some(Some("en0".into()))
    );
}

#[test]
fn withdrawn_consent_returns_to_default_routing() {
    let list = [nic("en0", Some("192.168.1.23")), tunnel("utun4")];
    assert_eq!(next_binding(None, &list, Some("en0")), Some(None));
}

/// Offline is not a reason to unbind: the next interface to come up is
/// bound then, and until then no route works either way.
#[test]
fn an_offline_host_keeps_its_binding() {
    let list = [tunnel("utun4")];
    assert_eq!(
        next_binding(Some(&consent("en0")), &list, Some("en0")),
        None
    );
}

/// A desktop adapter is a deliberate pick and is never swapped for another.
#[test]
fn a_pinned_host_binds_only_the_saved_adapter() {
    let list = [nic("Ethernet", Some("192.168.1.5"))];
    assert_eq!(
        binding(&consent("Ethernet"), &list, BindingPolicy::Pinned).as_deref(),
        Some("Ethernet")
    );
    let mut other = nic("Wi-Fi", Some("192.168.1.6"));
    other.index = 7;
    assert_eq!(
        binding(&consent("Ethernet"), &[other], BindingPolicy::Pinned),
        None
    );
}

#[test]
fn only_ios_follows_the_network() {
    let expected = if cfg!(target_os = "ios") {
        BindingPolicy::Follow
    } else {
        BindingPolicy::Pinned
    };
    assert_eq!(BindingPolicy::host(), expected);
}

/// The watcher's one step against the real inventory: saved consent binds
/// the interface that is up, and withdrawing it unbinds, with no restart.
#[test]
fn a_check_applies_saved_consent_and_its_withdrawal_to_the_process() {
    let _lock = crate::moss_ffi::MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let before = crate::moss_ffi::current_bind_interface();
    crate::moss_ffi::set_bind_interface(None);
    let directory = crate::test_temp_directory::TempDirectory::new("vpn-follow-check");
    let moss = crate::moss_ffi::MossFfiRuntime::load_default().expect("Moss runtime");
    let node = SharedMossNode::new(std::sync::Arc::new(moss));
    let interfaces = crate::network_inventory::list_interfaces().expect("inventory");
    let live = follow(&interfaces).map(|iface| iface.name.clone());

    check(directory.path(), &node);
    assert_eq!(
        crate::moss_ffi::current_bind_interface(),
        None,
        "no consent"
    );

    vpn_consent::save(directory.path(), &consent("saved-elsewhere")).expect("save");
    check(directory.path(), &node);
    assert_eq!(crate::moss_ffi::current_bind_interface(), live);

    vpn_consent::clear(directory.path()).expect("clear");
    check(directory.path(), &node);
    assert_eq!(crate::moss_ffi::current_bind_interface(), None);
    crate::moss_ffi::set_bind_interface(before);
}
