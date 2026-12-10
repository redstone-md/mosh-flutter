//! An in-process network for tests: endpoints by account, one inbox each, and
//! a link per direction that says how the far end is reachable and which
//! frames get lost on the way.
//!
//! Like Moss after MOSH-178, the net puts every account on a node id of its
//! own (`node-1`, `node-2`, ...). Links, mesh reports and sender-tagged
//! channels speak node ids; sessions speak accounts. A session that dialed a
//! node id, or read one as a counterpart, finds nobody here.

mod addresses;
mod authentication;
mod contact_routes;
mod observe;
mod onion;
mod streams;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::super::admission_authentication::sign_key_package;
use super::{
    call_packet_channel, reach_of, CallPackets, DmTransport, NodeAddressing, PeerTransport,
    PublishError,
};
use crate::account_id::AccountId;
use crate::conversation::mesh::{MeshInfo, PeerDetail};
use crate::moss_ffi::MossReceivedMessage;
use crate::onion_address::OnionAddress;
use crate::stream_transport::{passthrough_or_deframe, stream_inbox_channel};

type DropRule = Arc<dyn Fn(&str, &[u8]) -> bool + Send + Sync>;

#[derive(Default)]
struct Endpoint {
    /// Where this account's installation listens.
    node: String,
    inbox: Vec<MossReceivedMessage>,
    packet_inbox: Vec<MossReceivedMessage>,
    connect_requests: Vec<String>,
    heard: Vec<String>,
    room_discovery: HashMap<String, Vec<String>>,
    /// The transport turns every publish away, the way moss answers a
    /// node with nobody to hand the frame to.
    refuse_publishes: bool,
    /// The transport turns the next publish into a hard failure (the way
    /// moss answers a real transport fault, not a soft no-peers refusal).
    fail_publishes: bool,
    /// Every stream send this endpoint tried, delivered or not.
    stream_attempts: usize,
    /// Every call packet this endpoint tried to send to a node.
    direct_call_packets: usize,
    /// Publishes this endpoint tried per channel, refused or not.
    publishes: HashMap<String, usize>,
    /// The stream fast path refuses, the way a moss stream refuses a peer it
    /// cannot open.
    fail_streams: bool,
    /// The mesh report fails, the way moss's does while the node restarts:
    /// no report, and so no path to anyone.
    fail_mesh_reports: bool,
    mesh_reports: usize,
    /// The transport carries no contact routes, like a Tor that cannot
    /// start.
    no_contact_routes: bool,
    /// Frames received through contact routes, per channel.
    room_frames: HashMap<String, usize>,
    /// Rooms this endpoint opened, in order.
    rooms_opened: Vec<String>,
    /// Onion addresses its sessions described, by account.
    known_onions: HashMap<String, OnionAddress>,
    /// Nodes its sessions were told, by account, and since when its own runs.
    learned: HashMap<String, crate::node_addresses::NodeAddress>,
    since_ms: u64,
    open_rooms: std::collections::HashSet<String>,
    /// Open rooms this endpoint does not announce itself in.
    quiet_rooms: std::collections::HashSet<String>,
    /// Something demanded the transport. In an onion net an endpoint that
    /// was never started neither reaches anyone nor is reached.
    started: bool,
}

#[derive(Clone)]
struct Link {
    reach: PeerTransport,
    drop_if: Option<DropRule>,
    /// Moss lists the far end in its peer table. A room frame can cross a
    /// link moss does not list: gossip reaches the peer through others.
    listed: bool,
}

impl Link {
    fn new() -> Self {
        Self {
            reach: PeerTransport::None,
            drop_if: None,
            listed: true,
        }
    }

    /// How `reach` and the mesh report see this link.
    fn visible_reach(&self) -> PeerTransport {
        if self.listed {
            self.reach
        } else {
            PeerTransport::None
        }
    }
}

/// Endpoints by account; links by the node ids at both ends.
#[derive(Default)]
struct NetState {
    endpoints: HashMap<String, Endpoint>,
    links: HashMap<(String, String), Link>,
    routes: HashMap<String, contact_routes::MemoryRoute>,
    /// A Tor-like net: an endpoint reaches a peer only through the onion
    /// address its sessions learned for it.
    onions: bool,
    /// Moss after MOSH-178: see [`MemoryNet::private_addresses`].
    private_addresses: bool,
    moves: usize,
    onion: onion::OnionNet,
}

impl NetState {
    fn reports_fail(&self, account: &str) -> bool {
        self.endpoints
            .get(account)
            .is_some_and(|endpoint| endpoint.fail_mesh_reports)
    }

    /// Registers `account` on a node of its own the first time the net
    /// sees it.
    fn ensure(&mut self, account: &str) -> &mut Endpoint {
        let node = format!("node-{}", self.endpoints.len() + 1);
        self.endpoints
            .entry(account.to_owned())
            .or_insert_with(|| Endpoint {
                node,
                ..Endpoint::default()
            })
    }

    /// The net's directory: the one place it turns an account into a node.
    fn node_of(&self, account: &str) -> Option<&str> {
        Some(self.endpoints.get(account)?.node.as_str())
    }

    /// The directory read backwards, for frames tagged with a sender node.
    fn account_of(&self, node: &str) -> Option<&str> {
        self.endpoints
            .iter()
            .find(|(_, endpoint)| endpoint.node == node)
            .map(|(account, _)| account.as_str())
    }

    /// The link from `from`'s node to `to`'s node, both named by account.
    fn link_between(&mut self, from: &str, to: &str) -> &mut Link {
        let key = (self.ensure(from).node.clone(), self.ensure(to).node.clone());
        self.links.entry(key).or_insert_with(Link::new)
    }

    /// The link from `from` to `to` as `from`'s transport resolves `to`.
    fn link_to(&self, from: &str, to: &AccountId) -> Option<&Link> {
        let known = self.endpoints.get(from)?.known_onions.get(to.as_str());
        let started = |account: &str| {
            self.endpoints
                .get(account)
                .is_some_and(|endpoint| endpoint.started)
        };
        if self.onions
            && (known != Some(&onion_of(to.as_str())) || !started(from) || !started(to.as_str()))
        {
            return None;
        }
        let key = (self.node_of(from)?.to_owned(), self.dial_node(from, to)?);
        self.links.get(&key)
    }

    /// Delivers `from`'s frame over every link it has, the way a room
    /// publish fans out over the mesh.
    fn publish_over_links(
        &mut self,
        from: &str,
        room: &str,
        channel: &str,
        payload: &[u8],
    ) -> Result<(), PublishError> {
        let mut refused = false;
        if let Some(endpoint) = self.endpoints.get_mut(from) {
            *endpoint.publishes.entry(channel.to_string()).or_default() += 1;
            refused = endpoint.refuse_publishes;
        }
        let from_node = self.node_of(from).unwrap_or_default();
        let targets: Vec<(String, Option<DropRule>)> = self
            .links
            .iter()
            .filter(|((sender, _), link)| sender == from_node && link.reach != PeerTransport::None)
            .filter_map(|((_, to), link)| {
                Some((self.account_of(to)?.to_owned(), link.drop_if.clone()))
            })
            .filter(|(to, _)| self.hears_room(to, room))
            .collect();
        if refused || targets.is_empty() {
            return Err(PublishError::NoPeers("no peers reachable".to_string()));
        }
        if self
            .endpoints
            .get(from)
            .is_some_and(|endpoint| endpoint.fail_publishes)
        {
            return Err(PublishError::Other("publish failed".to_string()));
        }
        for (to, drop_if) in targets {
            if drop_if.is_some_and(|rule| rule(channel, payload)) {
                continue;
            }
            if let Some(endpoint) = self.endpoints.get_mut(&to) {
                endpoint.inbox.push(MossReceivedMessage {
                    channel: channel.to_string(),
                    payload: payload.to_vec(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryNet {
    state: Mutex<NetState>,
    /// Runs inside the next room open, before the net sees it.
    open_hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl MemoryNet {
    pub fn room_discovery(&self, peer: &str, room: &str) -> Option<Vec<String>> {
        self.lock()
            .endpoints
            .get(peer)?
            .room_discovery
            .get(room)
            .cloned()
    }

    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// A net that stands in for Tor: a peer is reached only through the
    /// onion address a session described for it, and every endpoint has one.
    pub fn onion_net() -> Arc<Self> {
        let net = Self::default();
        net.lock().onions = true;
        Arc::new(net)
    }

    /// The rooms `from` opened on this net.
    pub fn rooms_opened(&self, from: &str) -> Vec<String> {
        self.lock()
            .endpoints
            .get(from)
            .map(|endpoint| endpoint.rooms_opened.clone())
            .unwrap_or_default()
    }

    /// The endpoint of `account`, registered on first use.
    pub fn endpoint(self: &Arc<Self>, account: &str) -> Arc<MemoryTransport> {
        self.lock().ensure(account);
        Arc::new(MemoryTransport {
            net: Arc::clone(self),
            account: account.to_string(),
            identity: None,
        })
    }

    /// The node id `account` listens on, which only the net's own reports
    /// and sender-tagged channels show.
    pub fn node_of(&self, account: &str) -> String {
        self.lock().ensure(account).node.clone()
    }

    /// Make `from` see `to` as reachable this way, in that direction only.
    pub fn link(&self, from: &str, to: &str, reach: PeerTransport) {
        self.lock().link_between(from, to).reach = reach;
    }

    /// Both directions at once.
    pub fn link_both(&self, a: &str, b: &str, reach: PeerTransport) {
        self.link(a, b, reach);
        self.link(b, a, reach);
    }

    /// Lose every frame from `from` to `to` that the rule accepts, given
    /// the channel and the payload.
    pub fn drop_frames(
        &self,
        from: &str,
        to: &str,
        rule: impl Fn(&str, &[u8]) -> bool + Send + Sync + 'static,
    ) {
        self.lock().link_between(from, to).drop_if = Some(Arc::new(rule));
    }

    /// Frames from `from` still reach `to`, but `from`'s moss has no peer
    /// table row for `to` — the field case where gossip carries a chat that
    /// moss reports no path for.
    pub fn unlist(&self, from: &str, to: &str) {
        self.lock().link_between(from, to).listed = false;
    }

    /// Make every publish from `from` come back refused, or stop doing so.
    pub fn refuse_publishes(&self, from: &str, refuse: bool) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(from) {
            endpoint.refuse_publishes = refuse;
        }
    }

    /// Make every publish from `from` fail as a transport fault (never the
    /// soft no-peers refusal), or stop doing so.
    pub fn fail_publishes(&self, from: &str, fail: bool) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(from) {
            endpoint.fail_publishes = fail;
        }
    }

    /// Make every stream send from `from` fail, or stop doing so.
    pub fn fail_streams(&self, from: &str, fail: bool) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(from) {
            endpoint.fail_streams = fail;
        }
    }

    /// `peer`'s on-demand transport (Tor) stops, as in a new process; it
    /// runs again once something demands it.
    pub fn stop_on_demand(&self, peer: &str) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(peer) {
            endpoint.started = false;
        }
    }

    /// Make `from`'s mesh reports fail, or stop doing so.
    pub fn fail_mesh_reports(&self, from: &str, fail: bool) {
        if let Some(endpoint) = self.lock().endpoints.get_mut(from) {
            endpoint.fail_mesh_reports = fail;
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, NetState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

pub struct MemoryTransport {
    net: Arc<MemoryNet>,
    account: String,
    identity: Option<ed25519_dalek::SigningKey>,
}

impl MemoryTransport {
    /// The mesh report's peer rows, named by node id like Moss names them.
    fn reachable_peers(&self, state: &NetState) -> Vec<PeerDetail> {
        let own = state.node_of(&self.account).unwrap_or_default();
        state
            .links
            .iter()
            .filter(|((from, _), link)| from == own && link.visible_reach() != PeerTransport::None)
            .map(|((_, to), link)| PeerDetail {
                id: to.clone(),
                addr: String::new(),
                relayed: link.reach == PeerTransport::Relayed,
            })
            .collect()
    }
}

/// An endpoint is always up: its device link speaks for its own account.
impl super::super::devices::DeviceNode for Arc<MemoryTransport> {
    fn account(
        &mut self,
        _store: &crate::persistence::Persistence,
    ) -> Result<AccountId, super::super::PrivateDmRuntimeError> {
        Ok(AccountId::new(self.account.as_str()))
    }
}

mod transport;

/// The onion address an account answers on in an onion net.
pub fn onion_of(account: &str) -> OnionAddress {
    use sha2::{Digest, Sha256};
    OnionAddress::from_bytes(Sha256::digest(account.as_bytes()).into())
}
