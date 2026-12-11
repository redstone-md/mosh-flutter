//! Media on a call path: the packet goes the way the call allows, the
//! header reads what carried the last one, and what arrives tells whether
//! the onion route still carries the call.

use super::*;
use crate::moss_ffi::MossReceivedMessage;
use crate::private_dm_runtime::transport::call_packet_channel;
use crate::private_dm_runtime::transport::call_path::TOO_LARGE_FOR_ONION;

impl CallPaths {
    /// Sends one packet the way the call allows: over the onion while it is
    /// anonymous, direct once both users agreed, or direct as before when
    /// neither side asked for anonymity and `direct_allowed`.
    pub fn send(
        &self,
        peer: &AccountId,
        packet: &[u8],
        direct: &dyn DmTransport,
        direct_allowed: bool,
    ) -> Result<(), String> {
        let (anonymous, both_agreed, onion_open, largest) = {
            let paths = self.lock();
            let path = paths.get(peer);
            (
                path.is_some_and(|path| path.anonymous),
                path.is_some_and(Path::direct),
                path.is_some_and(|path| matches!(path.route, Leg::Ready(_))),
                path.map_or(ONION_PAYLOAD[0], largest_onion_packet),
            )
        };
        if anonymous && !both_agreed && packet.len() > largest {
            return Err(TOO_LARGE_FOR_ONION.into());
        }
        let (carrier, sent) = match (anonymous, both_agreed, onion_open) {
            (false, ..) if direct_allowed => {
                (Carrier::Direct, direct.send_call_packet(peer, packet))
            }
            (false, ..) => (Carrier::Direct, Err(NO_ANONYMOUS_PATH.into())),
            (true, true, _) => (Carrier::Direct, direct.send_call_packet(peer, packet)),
            (true, false, true) => (Carrier::Onion, self.send_onion(peer, packet)),
            (true, false, false) => (Carrier::Onion, Err(NO_PATH_YET.into())),
        };
        let now = (self.clock)();
        if let Some(path) = self.lock().get_mut(peer) {
            path.carrier = sent.is_ok().then_some(carrier);
            if sent.is_ok() && carrier == Carrier::Onion {
                path.sent_onion(now);
            }
        }
        sent
    }

    /// Notes, for every call, whether its peer's packets are among
    /// `packets`, just drained; a call silent too long renews its
    /// rendezvous on its next step (`watch.rs`).
    pub fn drained(&self, packets: &[MossReceivedMessage]) {
        let now = (self.clock)();
        for (peer, path) in self.lock().iter_mut() {
            let channel = call_packet_channel(peer);
            path.drained(packets.iter().any(|p| p.channel == channel), now);
        }
    }

    fn send_onion(&self, peer: &AccountId, packet: &[u8]) -> Result<(), String> {
        let onion = self.onion.as_ref().ok_or(NO_PATH_YET)?;
        let sent = onion.send(peer, packet);
        if sent.is_err() {
            let now = (self.clock)();
            if let Some(path) = self.lock().get_mut(peer) {
                path.route_broke(now);
            }
        }
        sent
    }

    /// The path as the header shows it, from what carried the last packet.
    pub fn route(&self, peer: &AccountId, direct: &dyn DmTransport) -> CallRoute {
        let (carrier, failed, ask_direct, hops, waits, fast) = {
            let paths = self.lock();
            let Some(path) = paths.get(peer) else {
                return CallRoute::default();
            };
            let failed = path.anonymous && path.failed() && !path.direct();
            let hops = match &path.route {
                Leg::Ready(route) => route.hops.clone(),
                _ => Vec::new(),
            };
            let fast = path.fast && path.carrier == Some(Carrier::Onion);
            (path.carrier, failed, path.asks(), hops, path.waits(), fast)
        };
        let (kind, relays) = match carrier {
            Some(Carrier::Onion) => (
                CallRouteKind::Onion,
                hops.into_iter().map(Into::into).collect(),
            ),
            Some(Carrier::Direct) if direct.reach(peer) == PeerTransport::Relayed => {
                (CallRouteKind::Relayed, Vec::new())
            }
            Some(Carrier::Direct) => (CallRouteKind::Direct, Vec::new()),
            None if failed => (CallRouteKind::Failed, Vec::new()),
            None => (CallRouteKind::Connecting, Vec::new()),
        };
        CallRoute {
            kind,
            relays,
            ask_direct,
            waits,
            fast,
        }
    }
}
