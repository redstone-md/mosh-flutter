//! Asks whether the bypass path is really cut by the VPN.
//!
//! Having no peer is not proof: a person whose contacts are all offline has
//! none either. What a kill switch does is specific: the same destination
//! answers through the tunnel and not through the physical adapter. So one
//! question is put to a tracker both ways, the UDP tracker `connect` Moss
//! itself sends to the same trackers, which says nothing about this account.
//! Dead Wi-Fi fails both ways and proves nothing; a path that answers through
//! the adapter is not blocked, however quiet the network is.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::network_inventory::NetworkInterfaceInfo;

/// Trackers Moss announces to by default (`moss/internal/mesh/config.go`),
/// so the probe contacts nobody the node does not already contact.
const TRACKERS: &[&str] = &[
    "tracker.opentrackr.org:1337",
    "open.demonii.com:1337",
    "tracker.torrent.eu.org:451",
    "open.stealth.si:80",
];

/// How long one tracker may take to answer.
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// BEP 15 `connect`: the protocol magic, action 0 and a transaction id.
const CONNECT_MAGIC: u64 = 0x0417_2710_1980;
const ACTION_CONNECT: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Probe {
    /// The tunnel carries the question and the adapter does not.
    Blocked,
    /// The adapter carries it: whatever is wrong is not the VPN.
    Clear,
    /// Neither path answered; the host is offline or the trackers are.
    Unknown,
}

/// The physical adapter a socket is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Adapter {
    pub name: String,
    pub index: u32,
}

impl Adapter {
    /// The adapter Moss is bound to now, as the inventory lists it.
    pub(crate) fn bound(interfaces: &[NetworkInterfaceInfo]) -> Option<Self> {
        let name = crate::moss_ffi::current_bind_interface()?;
        let index = interfaces.iter().find(|i| i.name == name)?.index;
        Some(Self { name, index })
    }
}

/// Puts the question through `adapter` and, only if that fails, through the
/// OS routing table. Takes two reply windows at most, after the name lookup.
pub(crate) fn probe(adapter: &Adapter) -> Probe {
    probe_targets(&resolve(TRACKERS), adapter, REPLY_TIMEOUT)
}

fn probe_targets(targets: &[SocketAddr], adapter: &Adapter, timeout: Duration) -> Probe {
    if answers(targets, Some(adapter), timeout) {
        return Probe::Clear;
    }
    judge(false, answers(targets, None, timeout))
}

fn judge(through_adapter: bool, through_default_route: bool) -> Probe {
    match (through_adapter, through_default_route) {
        (true, _) => Probe::Clear,
        (false, true) => Probe::Blocked,
        (false, false) => Probe::Unknown,
    }
}

fn resolve(hosts: &[&str]) -> Vec<SocketAddr> {
    hosts
        .iter()
        .filter_map(|host| host.to_socket_addrs().ok())
        .filter_map(|mut addresses| addresses.find(SocketAddr::is_ipv4))
        .collect()
}

/// Whether any of `targets` answers a tracker `connect` sent from a socket
/// that is pinned to `bind`, or routed by the OS for `None`. All are asked
/// at once and the first answer settles it. Every failure is a no: a refused
/// pin and silent trackers both mean the path did not answer.
fn answers(targets: &[SocketAddr], bind: Option<&Adapter>, timeout: Duration) -> bool {
    let exchange = || -> std::io::Result<bool> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        if let Some(adapter) = bind {
            pin::to_adapter(&socket, adapter)?;
        }
        let transaction: u32 = rand::random();
        let request = connect_request(transaction);
        let asked = targets
            .iter()
            .filter(|target| socket.send_to(&request, target).is_ok())
            .count();
        if asked == 0 {
            return Ok(false);
        }
        let deadline = Instant::now() + timeout;
        let mut reply = [0u8; 32];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            socket.set_read_timeout(Some(left))?;
            let (received, from) = socket.recv_from(&mut reply)?;
            if targets.contains(&from) && is_connect_reply(&reply[..received], transaction) {
                return Ok(true);
            }
        }
    };
    exchange().unwrap_or(false)
}

fn connect_request(transaction: u32) -> [u8; 16] {
    let mut request = [0u8; 16];
    request[..8].copy_from_slice(&CONNECT_MAGIC.to_be_bytes());
    request[8..12].copy_from_slice(&ACTION_CONNECT.to_be_bytes());
    request[12..].copy_from_slice(&transaction.to_be_bytes());
    request
}

fn is_connect_reply(reply: &[u8], transaction: u32) -> bool {
    reply.len() >= 16
        && reply[..4] == ACTION_CONNECT.to_be_bytes()
        && reply[4..8] == transaction.to_be_bytes()
}

/// Pins a socket to one interface, the way Moss pins its own
/// (`moss/internal/transport/bind_*.go`).
mod pin {
    use super::Adapter;
    use std::io;
    use std::net::UdpSocket;

    #[cfg(unix)]
    fn set(socket: &UdpSocket, level: i32, option: i32, value: &[u8]) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        use std::os::raw::{c_int, c_void};
        extern "C" {
            fn setsockopt(
                socket: c_int,
                level: c_int,
                name: c_int,
                value: *const c_void,
                length: u32,
            ) -> c_int;
        }
        // SAFETY: `value` is a live slice for the whole call and its length
        // is passed with it; the descriptor is owned by `socket`.
        let code = unsafe {
            setsockopt(
                socket.as_raw_fd(),
                level,
                option,
                value.as_ptr().cast(),
                value.len() as u32,
            )
        };
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// `IP_BOUND_IF` at `IPPROTO_IP`, by interface index.
    #[cfg(target_vendor = "apple")]
    pub(super) fn to_adapter(socket: &UdpSocket, adapter: &Adapter) -> io::Result<()> {
        const IPPROTO_IP: i32 = 0;
        const IP_BOUND_IF: i32 = 25;
        set(
            socket,
            IPPROTO_IP,
            IP_BOUND_IF,
            &adapter.index.to_ne_bytes(),
        )
    }

    /// `SO_BINDTODEVICE` at `SOL_SOCKET`, by interface name.
    #[cfg(all(unix, not(target_vendor = "apple")))]
    pub(super) fn to_adapter(socket: &UdpSocket, adapter: &Adapter) -> io::Result<()> {
        const SOL_SOCKET: i32 = 1;
        const SO_BINDTODEVICE: i32 = 25;
        set(socket, SOL_SOCKET, SO_BINDTODEVICE, adapter.name.as_bytes())
    }

    /// `IP_UNICAST_IF` at `IPPROTO_IP`, by interface index in network order.
    #[cfg(windows)]
    pub(super) fn to_adapter(socket: &UdpSocket, adapter: &Adapter) -> io::Result<()> {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::setsockopt;
        const IPPROTO_IP: i32 = 0;
        const IP_UNICAST_IF: i32 = 31;
        let index = adapter.index.to_be_bytes();
        // SAFETY: `index` outlives the call and its length is passed with it;
        // the socket handle is owned by `socket`.
        let code = unsafe {
            setsockopt(
                socket.as_raw_socket() as usize,
                IPPROTO_IP,
                IP_UNICAST_IF,
                index.as_ptr(),
                index.len() as i32,
            )
        };
        if code == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
#[path = "vpn_probe_tests.rs"]
mod tests;
