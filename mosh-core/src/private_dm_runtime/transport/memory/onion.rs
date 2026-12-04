//! The Moss onion of the test net (MOSH-179): relays that declare an
//! operator, mailboxes registered at them, and routes from one endpoint's
//! mailbox to another's. A packet arrives tagged with the sender's mailbox,
//! never its node, the way Moss delivers a rendezvous exit.
use super::*;
use crate::private_dm_runtime::transport::{CallOnion, OnionHop, RendezvousAddress};

#[derive(Default)]
struct OnionCall {
    local: Option<RendezvousAddress>,
    remote: Option<RendezvousAddress>,
    route: Vec<OnionHop>,
}

#[derive(Default)]
pub(super) struct OnionNet {
    relays: Vec<OnionHop>,
    /// Which account registered each mailbox.
    mailboxes: HashMap<String, String>,
    /// By the account that opened them and the counterpart.
    calls: HashMap<(String, String), OnionCall>,
    /// Every relay refuses, the way Moss answers with no consenting relay.
    broken: bool,
    issued: u64,
    sent: HashMap<String, usize>,
}

impl OnionNet {
    fn operator(&self, relay: &str) -> Option<&str> {
        self.relays
            .iter()
            .find(|hop| hop.id == relay)
            .map(|hop| hop.operator.as_str())
    }

    fn relay(&self, id: &str) -> Option<OnionHop> {
        self.relays.iter().find(|hop| hop.id == id).cloned()
    }

    fn issue(&mut self) -> String {
        self.issued += 1;
        format!("{:064x}", self.issued)
    }

    /// The counterpart whose mailbox `sender` is, as `at` opened its call.
    pub(super) fn sender(&self, at: &str, sender: &str) -> Option<String> {
        self.calls
            .iter()
            .find(|((owner, _), call)| {
                owner == at && call.remote.as_ref().is_some_and(|r| r.mailbox() == sender)
            })
            .map(|((_, peer), _)| peer.clone())
    }

    fn open_rendezvous(
        &mut self,
        owner: &str,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
    ) -> Result<RendezvousAddress, String> {
        let avoided = avoid.map(RendezvousAddress::relay);
        let avoided_operator = avoided.and_then(|relay| self.operator(relay));
        let relay = self
            .relays
            .iter()
            .filter(|hop| !self.broken && Some(hop.id.as_str()) != avoided)
            .find(|hop| !max || Some(hop.operator.as_str()) != avoided_operator)
            .map(|hop| hop.id.clone())
            .ok_or("no consenting relay")?;
        let mailbox = self.issue();
        let address = RendezvousAddress::try_from(format!("{mailbox}.{relay}.02"))?;
        self.mailboxes.insert(mailbox, owner.to_owned());
        let call = self
            .calls
            .entry((owner.to_owned(), peer.as_str().to_owned()))
            .or_default();
        if let Some(old) = call.local.replace(address.clone()) {
            self.mailboxes.remove(old.mailbox());
        }
        Ok(address)
    }

    fn open_route(
        &mut self,
        owner: &str,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), String> {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        let local = self
            .calls
            .get(&key)
            .and_then(|call| call.local.clone())
            .ok_or("no rendezvous for this call")?;
        if self.broken || !self.mailboxes.contains_key(remote.mailbox()) {
            return Err("the route did not confirm".into());
        }
        let first = self.relay(local.relay()).ok_or("unknown relay")?;
        let last = self.relay(remote.relay()).ok_or("unknown relay")?;
        let mut route = vec![first.clone()];
        if max {
            let middle = self
                .relays
                .iter()
                .find(|hop| hop.operator != first.operator && hop.operator != last.operator)
                .filter(|_| first.operator != last.operator)
                .ok_or("no relays of three operators")?;
            route.push(middle.clone());
        }
        route.push(last);
        let call = self.calls.entry(key).or_default();
        call.remote = Some(remote.clone());
        call.route = route;
        Ok(())
    }

    /// Hands `packet` to the owner of the counterpart's mailbox, tagged with
    /// the sender's own mailbox.
    fn send(&mut self, owner: &str, peer: &AccountId) -> Result<(String, String), String> {
        let call = self
            .calls
            .get(&(owner.to_owned(), peer.as_str().to_owned()))
            .filter(|call| !call.route.is_empty() && !self.broken)
            .ok_or("no onion route")?;
        let (local, remote) = (call.local.as_ref(), call.remote.as_ref());
        let sender = local.ok_or("no rendezvous")?.mailbox().to_owned();
        let to = self
            .mailboxes
            .get(remote.ok_or("no route")?.mailbox())
            .cloned()
            .ok_or("the mailbox is gone")?;
        *self.sent.entry(owner.to_owned()).or_default() += 1;
        Ok((to, sender))
    }

    fn close(&mut self, owner: &str, peer: &AccountId) {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        if let Some(local) = self.calls.remove(&key).and_then(|call| call.local) {
            self.mailboxes.remove(local.mailbox());
        }
    }
}

impl MemoryNet {
    /// A consenting relay run by `operator`; answers its id.
    pub fn add_onion_relay(&self, operator: &str) -> String {
        let mut state = self.lock();
        let id = format!("{:064x}", 0xfeed_0000_u64 + state.onion.relays.len() as u64);
        state.onion.relays.push(OnionHop {
            id: id.clone(),
            operator: operator.to_owned(),
        });
        id
    }

    /// Every relay refuses from now on, or stops doing so.
    pub fn break_onion(&self, broken: bool) {
        self.lock().onion.broken = broken;
    }

    /// How many call packets `from` sent over the onion.
    pub fn onion_packets(&self, from: &str) -> usize {
        self.lock().onion.sent.get(from).copied().unwrap_or(0)
    }

    /// The mailboxes and relays `at` was told about `peer`'s side of a call.
    pub fn onion_seen(&self, at: &str, peer: &str) -> Vec<String> {
        let state = self.lock();
        let Some(call) = state.onion.calls.get(&(at.to_owned(), peer.to_owned())) else {
            return Vec::new();
        };
        let remote = call.remote.iter().flat_map(|r| [r.mailbox(), r.relay()]);
        remote
            .chain(call.route.iter().map(|hop| hop.id.as_str()))
            .map(str::to_owned)
            .collect()
    }
}

/// One endpoint's side of the onion.
pub(super) struct MemoryCallOnion {
    pub(super) net: Arc<MemoryNet>,
    pub(super) account: String,
}

impl CallOnion for MemoryCallOnion {
    fn open_rendezvous(
        &self,
        peer: &AccountId,
        avoid: Option<&RendezvousAddress>,
        max: bool,
    ) -> Result<RendezvousAddress, String> {
        let mut state = self.net.lock();
        state.onion.open_rendezvous(&self.account, peer, avoid, max)
    }

    fn open_route(
        &self,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), String> {
        let mut state = self.net.lock();
        state.onion.open_route(&self.account, peer, remote, max)
    }

    fn send(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let mut state = self.net.lock();
        let (to, sender) = state.onion.send(&self.account, peer)?;
        let endpoint = state.endpoints.get_mut(&to).ok_or("peer missing")?;
        endpoint.packet_inbox.push(MossReceivedMessage {
            channel: format!("{}{sender}", crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX),
            payload: packet.to_vec(),
        });
        Ok(())
    }

    fn route(&self, peer: &AccountId) -> Vec<OnionHop> {
        let state = self.net.lock();
        let key = (self.account.clone(), peer.as_str().to_owned());
        state
            .onion
            .calls
            .get(&key)
            .map(|call| call.route.clone())
            .unwrap_or_default()
    }

    fn close(&self, peer: &AccountId) {
        self.net.lock().onion.close(&self.account, peer);
    }
}
