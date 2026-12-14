//! Interface inventory for every host but Windows.
//!
//! There is no driver-filled interface type to read here, so a NIC is
//! classified by its kernel name. Apple's names are a closed set (`en`,
//! `pdp_ip`, `utun`, `ipsec`, ...), which makes that exact on iOS and macOS;
//! on Linux it stays a liberal guess.
use super::{name_looks_virtual, name_looks_vpn, NetworkInterfaceInfo};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

/// Where the egress probe pretends to send. Nothing is transmitted: a UDP
/// `connect` only asks the routing table for a source address. The same
/// public address the Windows path hands `GetBestRoute2`.
const EGRESS_PROBE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 53);

/// Apple tunnels that carry a VPN: `utun` (Network Extension, WireGuard,
/// OpenVPN), `ipsec` (built-in IKEv2/IPsec) and `ppp` (L2TP).
const APPLE_VPN_PREFIXES: &[&str] = &["utun", "ipsec", "ppp"];

/// Apple interfaces that are up and addressed but lead nowhere a peer can be
/// reached: AirDrop/AirPlay links, the Personal Hotspot access point, and the
/// legacy tunnel stubs.
const APPLE_VIRTUAL_PREFIXES: &[&str] = &["awdl", "llw", "ap", "anpi", "gif", "stf"];

pub fn enumerate() -> Result<Vec<NetworkInterfaceInfo>, String> {
    let raw = if_addrs::get_if_addrs().map_err(|e| e.to_string())?;
    let addresses = raw
        .into_iter()
        .map(|iface| RawAddress {
            is_loopback: iface.is_loopback(),
            ip: iface.ip(),
            index: iface.index.unwrap_or(0),
            name: iface.name,
        })
        .collect::<Vec<_>>();
    Ok(inventory(
        &addresses,
        egress_ipv4(),
        cfg!(target_vendor = "apple"),
    ))
}

/// One address of one interface, as the OS lists them.
pub(super) struct RawAddress {
    pub name: String,
    pub index: u32,
    pub ip: IpAddr,
    pub is_loopback: bool,
}

/// Folds the per-address list into one entry per interface.
///
/// `egress` is the source address the OS would use to reach the internet;
/// the interface that owns it is the default route. A tunnel counts as a VPN
/// only once it has a routable address: iOS and macOS keep several idle
/// `utun` devices with nothing but a link-local IPv6 address, and those own
/// nobody's traffic.
pub(super) fn inventory(
    addresses: &[RawAddress],
    egress: Option<Ipv4Addr>,
    apple: bool,
) -> Vec<NetworkInterfaceInfo> {
    let mut by_name: BTreeMap<&str, (NetworkInterfaceInfo, bool)> = BTreeMap::new();
    for address in addresses {
        let (entry, routable) = by_name
            .entry(&address.name)
            .or_insert_with(|| (describe(address, apple), false));
        *routable |= is_routable(address.ip);
        if entry.index == 0 {
            entry.index = address.index;
        }
        if let IpAddr::V4(v4) = address.ip {
            entry.ipv4.get_or_insert_with(|| v4.to_string());
            entry.is_default_route |= egress == Some(v4);
        }
    }
    by_name
        .into_values()
        .map(|(mut info, routable)| {
            info.is_vpn &= routable;
            info
        })
        .collect()
}

fn describe(address: &RawAddress, apple: bool) -> NetworkInterfaceInfo {
    let mut info = NetworkInterfaceInfo {
        name: address.name.clone(),
        description: String::new(),
        index: address.index,
        ipv4: None,
        is_loopback: address.is_loopback,
        is_up: true,
        is_virtual: name_looks_virtual(&address.name),
        is_vpn: !address.is_loopback && name_looks_vpn(&address.name),
        is_default_route: false,
    };
    if apple {
        classify_apple(&mut info);
    }
    info
}

fn classify_apple(info: &mut NetworkInterfaceInfo) {
    let kind = info.name.trim_end_matches(|c: char| c.is_ascii_digit());
    if APPLE_VPN_PREFIXES.contains(&kind) {
        info.is_virtual = true;
        info.is_vpn = true;
    } else if APPLE_VIRTUAL_PREFIXES.contains(&kind) || is_sharing_bridge(&info.name) {
        info.is_virtual = true;
    }
}

/// Personal Hotspot and Internet Sharing bridges are numbered from 100.
/// `bridge0` on a Mac is the Thunderbolt Bridge, a real link to another host.
fn is_sharing_bridge(name: &str) -> bool {
    name.strip_prefix("bridge")
        .and_then(|unit| unit.parse::<u32>().ok())
        .is_some_and(|unit| unit >= 100)
}

fn is_routable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_link_local(),
        IpAddr::V6(v6) => !v6.is_loopback() && (v6.segments()[0] & 0xffc0) != 0xfe80,
    }
}

/// The IPv4 source address the routing table picks for public traffic, or
/// `None` when the host is offline. Longest-prefix match and metrics are the
/// kernel's own, so a split-default tunnel wins here as it does for traffic.
fn egress_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(EGRESS_PROBE).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

#[cfg(test)]
#[path = "fallback_tests.rs"]
mod tests;
