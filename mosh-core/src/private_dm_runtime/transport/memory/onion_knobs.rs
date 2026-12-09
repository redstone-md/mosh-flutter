//! The test net's onion controls (MOSH-179, MOSH-191): its relays, how
//! they misbehave and how long routes take, and what the onion carried.
use super::*;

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

    /// A fast relay run by `operator` that redeems tokens of `issuer`;
    /// answers its id.
    pub fn add_fast_relay(&self, operator: &str, issuer: [u8; 32]) -> String {
        let id = self.add_onion_relay(operator);
        let fast = FastRelay {
            issuer,
            spent: HashSet::new(),
            full: false,
        };
        self.lock().onion.fast.insert(id.clone(), fast);
        id
    }

    /// The fast relay `id` is over its bandwidth limit from now on.
    pub fn fill_fast_relay(&self, id: &str) {
        if let Some(fast) = self.lock().onion.fast.get_mut(id) {
            fast.full = true;
        }
    }

    /// Every relay refuses from now on, or stops doing so.
    pub fn break_onion(&self, broken: bool) {
        self.lock().onion.broken = broken;
    }

    /// The relay `id` takes routes from now on and drops what they carry,
    /// or stops doing so.
    pub fn silence_onion_relay(&self, id: &str, silent: bool) {
        mark(&mut self.lock().onion.silent, id, silent);
    }

    /// The relay `id` carries packets on from now on but drops those it
    /// hands down to the mailboxes waiting at it, or stops doing so.
    pub fn deafen_onion_relay(&self, id: &str, deaf: bool) {
        mark(&mut self.lock().onion.deaf, id, deaf);
    }

    /// The relays `ids` share one subnet from now on, which no other
    /// relay is in.
    pub fn share_subnet(&self, ids: &[&str]) {
        let mut state = self.lock();
        let subnets = &mut state.onion.subnets;
        let subnet = subnets.len();
        for id in ids {
            subnets.insert((*id).to_owned(), subnet);
        }
    }

    /// The net's time moves on through `pass` while a route confirms.
    pub fn pass_onion_time(&self, pass: impl Fn(Duration) + Send + Sync + 'static) {
        self.lock().onion.pass = Some(Arc::new(pass));
    }

    /// Every route takes `time` to confirm from now on.
    pub fn confirm_onion_routes_in(&self, time: Duration) {
        self.lock().onion.confirm_in = time;
    }

    /// The next route `account` opens loses its probe, so it fails to
    /// confirm after waiting for it.
    pub fn lose_next_probe(&self, account: &str) {
        self.lock().onion.lose_probe.insert(account.to_owned());
    }

    /// The ids of the net's onion relays, in the order they were added.
    pub fn onion_relays(&self) -> Vec<String> {
        self.lock()
            .onion
            .relays
            .iter()
            .map(|hop| hop.id.clone())
            .collect()
    }

    /// The relay `account`'s call rendezvous waits at.
    pub fn rendezvous_relay(&self, account: &str) -> Option<String> {
        let state = self.lock();
        let mut calls = state.onion.calls.iter();
        let (_, call) =
            calls.find(|((owner, _), call)| owner == account && call.local.is_some())?;
        call.local.as_ref().map(|local| local.relay().to_owned())
    }

    /// How many rendezvous were opened on the net.
    pub fn rendezvous_opened(&self) -> u64 {
        self.lock().onion.issued
    }

    /// How many call packets `from` sent over the onion.
    pub fn onion_packets(&self, from: &str) -> usize {
        self.lock().onion.sent.get(from).copied().unwrap_or(0)
    }
}

/// Puts `id` in `relays`, or takes it out.
fn mark(relays: &mut HashSet<String>, id: &str, on: bool) {
    if on {
        relays.insert(id.to_owned());
    } else {
        relays.remove(id);
    }
}
