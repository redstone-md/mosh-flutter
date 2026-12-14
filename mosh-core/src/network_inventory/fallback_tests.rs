use super::*;

fn address(name: &str, index: u32, ip: &str) -> RawAddress {
    RawAddress {
        name: name.into(),
        index,
        ip: ip.parse().unwrap(),
        is_loopback: name.starts_with("lo"),
    }
}

fn named<'a>(list: &'a [NetworkInterfaceInfo], name: &str) -> &'a NetworkInterfaceInfo {
    list.iter().find(|iface| iface.name == name).unwrap()
}

/// An iPhone on Wi-Fi with a WireGuard-style VPN up: the tunnel owns the
/// default route, the radio does not.
#[test]
fn an_iphone_tunnel_owning_egress_is_the_vpn() {
    let list = inventory(
        &[
            address("lo0", 1, "127.0.0.1"),
            address("en0", 14, "fe80::1c2b:3aff:fe4d:5e6f"),
            address("en0", 14, "192.168.1.23"),
            address("pdp_ip0", 3, "10.42.7.9"),
            address("utun0", 9, "fe80::a1b2:c3d4:e5f6:789a"),
            address("utun4", 22, "10.8.0.2"),
        ],
        Some("10.8.0.2".parse().unwrap()),
        true,
    );
    let tunnel = named(&list, "utun4");
    assert!(tunnel.is_vpn && tunnel.is_virtual && tunnel.is_default_route);
    let wifi = named(&list, "en0");
    assert!(!wifi.is_vpn && !wifi.is_virtual && !wifi.is_default_route);
    assert_eq!(wifi.ipv4.as_deref(), Some("192.168.1.23"));
    assert!(!named(&list, "pdp_ip0").is_virtual);
}

/// The idle system tunnels every iPhone carries must not read as a VPN.
#[test]
fn an_idle_link_local_tunnel_is_not_a_vpn() {
    let list = inventory(
        &[
            address("en0", 14, "192.168.1.23"),
            address("utun0", 9, "fe80::a1b2:c3d4:e5f6:789a"),
        ],
        Some("192.168.1.23".parse().unwrap()),
        true,
    );
    let idle = named(&list, "utun0");
    assert!(idle.is_virtual, "still never a bypass candidate");
    assert!(!idle.is_vpn);
    assert!(named(&list, "en0").is_default_route);
}

/// Built-in IKEv2 shows up as `ipsec0`, which no VPN product name matches.
#[test]
fn the_builtin_ikev2_tunnel_is_a_vpn_and_not_a_bypass_adapter() {
    let list = inventory(
        &[
            address("pdp_ip0", 3, "10.42.7.9"),
            address("ipsec0", 17, "172.16.5.4"),
        ],
        Some("172.16.5.4".parse().unwrap()),
        true,
    );
    let tunnel = named(&list, "ipsec0");
    assert!(tunnel.is_vpn && tunnel.is_virtual && tunnel.is_default_route);
}

/// Personal Hotspot and AirDrop links have addresses and reach no peer.
#[test]
fn hotspot_and_airdrop_links_are_virtual_without_being_a_vpn() {
    let list = inventory(
        &[
            address("bridge100", 20, "172.20.10.1"),
            address("ap1", 12, "fe80::1"),
            address("awdl0", 11, "fe80::2"),
            address("llw0", 13, "fe80::3"),
            address("en0", 14, "192.168.1.23"),
        ],
        None,
        true,
    );
    for name in ["bridge100", "ap1", "awdl0", "llw0"] {
        let iface = named(&list, name);
        assert!(iface.is_virtual && !iface.is_vpn, "{name}");
    }
    assert!(!named(&list, "en0").is_virtual);
}

/// Apple's short prefixes mean nothing on Linux: a `bridge100` there keeps
/// whatever the generic name guess says.
#[test]
fn apple_names_do_not_classify_other_hosts() {
    let list = inventory(&[address("bridge100", 2, "10.0.0.1")], None, false);
    assert!(!named(&list, "bridge100").is_virtual);
}

#[test]
fn an_offline_host_has_no_default_route() {
    let list = inventory(&[address("en0", 14, "169.254.10.2")], None, true);
    assert!(!named(&list, "en0").is_default_route);
}

#[test]
fn link_local_addresses_are_not_routable() {
    assert!(!is_routable("169.254.1.1".parse().unwrap()));
    assert!(!is_routable("fe80::1".parse().unwrap()));
    assert!(!is_routable("::1".parse().unwrap()));
    assert!(is_routable("10.0.0.1".parse().unwrap()));
    assert!(is_routable("2001:db8::1".parse().unwrap()));
}

/// The probe is a real routing-table lookup: on a connected host exactly
/// the interface that owns the answer is marked, and offline none is.
#[test]
fn the_live_inventory_marks_at_most_the_egress_interface() {
    let list = enumerate().expect("inventory");
    let marked = list.iter().filter(|iface| iface.is_default_route).count();
    assert_eq!(marked, usize::from(egress_ipv4().is_some()));
}

/// A Mac's Thunderbolt Bridge links two computers and can carry Moss.
#[test]
fn a_thunderbolt_bridge_stays_a_physical_adapter() {
    let list = inventory(&[address("bridge0", 9, "169.254.20.1")], None, true);
    assert!(!named(&list, "bridge0").is_virtual);
}
