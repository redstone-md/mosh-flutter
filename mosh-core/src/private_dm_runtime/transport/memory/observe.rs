//! What a test reads back from the net: what each endpoint tried.
use super::*;

impl MemoryNet {
    /// Runs `hook` inside the next room open on this net, before the net
    /// sees it, as a slow Moss join would leave room for others to act.
    pub fn on_next_room_open(&self, hook: impl FnOnce() + Send + 'static) {
        *self.open_hook.lock().unwrap() = Some(Box::new(hook));
    }

    pub(super) fn run_open_hook(&self) {
        let hook = self.open_hook.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// How many stream sends `from` tried.
    pub fn stream_attempts(&self, from: &str) -> usize {
        self.lock()
            .endpoints
            .get(from)
            .map_or(0, |endpoint| endpoint.stream_attempts)
    }

    /// How many publishes `from` tried on `channel`.
    pub fn publish_attempts(&self, from: &str, channel: &str) -> usize {
        self.lock()
            .endpoints
            .get(from)
            .and_then(|endpoint| endpoint.publishes.get(channel).copied())
            .unwrap_or(0)
    }

    /// Whether something demanded `peer`'s transport.
    pub fn started(&self, peer: &str) -> bool {
        self.lock()
            .endpoints
            .get(peer)
            .is_some_and(|endpoint| endpoint.started)
    }

    /// How many call packets `from` tried to send to a node.
    pub fn direct_call_packets(&self, from: &str) -> usize {
        self.lock()
            .endpoints
            .get(from)
            .map_or(0, |endpoint| endpoint.direct_call_packets)
    }

    /// How many publishes `from` tried on any channel.
    pub fn all_publish_attempts(&self, from: &str) -> usize {
        self.lock()
            .endpoints
            .get(from)
            .map_or(0, |endpoint| endpoint.publishes.values().sum())
    }

    /// Full diagnostic reads made by an endpoint, including failed reads.
    pub fn mesh_reports(&self, from: &str) -> usize {
        self.lock()
            .endpoints
            .get(from)
            .map_or(0, |endpoint| endpoint.mesh_reports)
    }

    /// The peers `from` asked the transport to reach, in order.
    pub fn connect_requests(&self, from: &str) -> Vec<String> {
        self.lock()
            .endpoints
            .get(from)
            .map(|endpoint| endpoint.connect_requests.clone())
            .unwrap_or_default()
    }

    /// The peers `from` told the transport it heard again, in order.
    pub fn heard_peers(&self, from: &str) -> Vec<String> {
        self.lock()
            .endpoints
            .get(from)
            .map(|endpoint| endpoint.heard.clone())
            .unwrap_or_default()
    }

    /// The rooms `from` has open now, in name order.
    pub fn open_room_names(&self, from: &str) -> Vec<String> {
        let state = self.lock();
        let mut rooms: Vec<String> = state
            .endpoints
            .get(from)
            .map(|endpoint| endpoint.open_rooms.iter().cloned().collect())
            .unwrap_or_default();
        rooms.sort();
        rooms
    }

    /// The open rooms `from` tells where its node runs, in name order.
    pub fn announced_rooms(&self, from: &str) -> Vec<String> {
        let quiet = self
            .lock()
            .endpoints
            .get(from)
            .map(|endpoint| endpoint.quiet_rooms.clone())
            .unwrap_or_default();
        let mut rooms = self.open_room_names(from);
        rooms.retain(|room| !quiet.contains(room));
        rooms
    }
}
