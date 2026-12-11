use super::{
    diagnostics::Longest,
    library::Engine,
    packets::{capacity, Carrier, Sender},
    state::State,
    types::Snapshot,
};
use crate::account_id::AccountId;
use crate::private_dm_runtime::transport::{CallRoute, CallRouteKind, DmTransport, PeerTransport};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(super) struct Reporter {
    statistics: Instant,
    /// When the device list was last asked; `None` asks at the next pass,
    /// so a call's first status lines already carry the audio route.
    devices_at: Option<Instant>,
    /// Where the platform plays the call and how loud, from its last device
    /// list; only iOS reports one.
    audio_route: Value,
    disconnected: Option<Instant>,
    /// Since when an anonymous call has been waiting for its path.
    path_wait: Option<Instant>,
    /// ICE was failed at the last statistics.
    ice_failed_last: bool,
    /// ICE has failed since the owner last asked.
    ice_failure_pending: bool,
    budget: u64,
    /// A picked device left the inventory since the owner last asked.
    devices_lost: bool,
    connected_once: bool,
    diagnostics: super::diagnostics::Monitor,
}

impl Reporter {
    pub fn new() -> Self {
        Self {
            statistics: Instant::now(),
            devices_at: None,
            audio_route: Value::Null,
            disconnected: None,
            path_wait: None,
            ice_failed_last: false,
            ice_failure_pending: false,
            budget: 0,
            devices_lost: false,
            connected_once: false,
            diagnostics: Default::default(),
        }
    }
    fn refresh_devices(&mut self, engine: &mut Engine, state: &mut State) -> Result<(), String> {
        if self
            .devices_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return Ok(());
        }
        self.devices_at = Some(Instant::now());
        let devices = engine.ask(json!({"action":"devices"}))?;
        self.audio_route = devices["route"].clone();
        state.snapshot.inputs =
            serde_json::from_value(devices["inputs"].clone()).unwrap_or_default();
        state.snapshot.outputs =
            serde_json::from_value(devices["outputs"].clone()).unwrap_or_default();
        self.devices_lost |= super::devices::drop_missing(
            &mut state.choices,
            &state.snapshot.inputs,
            &state.snapshot.outputs,
        );
        Ok(())
    }

    /// Whether a picked device left the inventory since the last ask, so the
    /// engine has to fall back. Each loss is told once.
    pub fn take_devices_lost(&mut self) -> bool {
        std::mem::take(&mut self.devices_lost)
    }

    /// Whether ICE has failed since the last ask. Each failure is told
    /// once; a restart that fails again is a new one.
    pub fn take_ice_failure(&mut self) -> bool {
        std::mem::take(&mut self.ice_failure_pending)
    }

    /// A failure is told once when ICE turns Failed, not while it stays so.
    fn note_ice(&mut self, connection: &Value) {
        let ice_failed = connection == "Failed";
        self.ice_failure_pending |= ice_failed && !self.ice_failed_last;
        self.ice_failed_last = ice_failed;
    }

    pub fn update(
        &mut self,
        engine: &mut Engine,
        peer: Option<&AccountId>,
        ready: bool,
        transport: &dyn DmTransport,
        sender: &Sender,
        state: &mut State,
    ) -> Result<(), String> {
        let route = peer.map_or(PeerTransport::None, |peer| transport.reach(peer));
        let carrier = carrier(&state.snapshot.route, route);
        sender.carrier(carrier);
        let budget = capacity(carrier).encoder_bits_per_second;
        if self.budget != budget {
            engine.ask(json!({"action":"budget","max_bps":budget}))?;
            self.budget = budget;
        }
        if self.statistics.elapsed() < Duration::from_millis(250) {
            return Ok(());
        }
        self.statistics = Instant::now();
        self.refresh_devices(engine, state)?;
        let mut snapshot = engine.ask(json!({"action":"snapshot"}))?;
        snapshot["audio_route"] = self.audio_route.clone();
        state.snapshot.packets_dropped = sender.dropped();
        self.note_ice(&snapshot["connection"]);
        let connected = matches!(
            snapshot["connection"].as_str(),
            Some("Connected" | "Completed")
        ) && (route != PeerTransport::None
            || matches!(carrier, Carrier::Onion | Carrier::FastOnion));
        state.snapshot.ready = ready && connected;
        self.connected_once |= connected;
        state.snapshot.reconnecting = self.connected_once && !state.snapshot.ready;
        let now = Instant::now();
        let waiting = state.snapshot.route.waits;
        let held = super::recovery::held(&mut self.path_wait, waiting, now);
        state.snapshot.failed =
            super::recovery::expired(&mut self.disconnected, connected || held, now);
        read_encoder(&mut state.snapshot, &snapshot["encoder"]);
        let mut stalls = std::mem::take(&mut state.stalls);
        stalls.drain = Longest(engine.take_longest_pass_gap());
        let pipeline = super::diagnostics::Pipeline {
            sender_dropped: sender.dropped(),
            stalls,
        };
        self.diagnostics.update(route, state, &snapshot, pipeline);
        Ok(())
    }
}

/// The encoder as the engine's snapshot reports it.
fn read_encoder(snapshot: &mut Snapshot, encoder: &Value) {
    snapshot.encoder = encoder["implementation"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    snapshot.codec = encoder["codec"].as_str().map(str::to_string);
    snapshot.video_width = encoder["width"].as_u64().unwrap_or(0) as u32;
    snapshot.video_height = encoder["height"].as_u64().unwrap_or(0) as u32;
    snapshot.video_fps = encoder["fps"].as_f64().unwrap_or(0.0);
}

/// Audio per packet in an anonymous call, asked of both sides before they
/// negotiate. The onion charges a whole Sphinx packet for each, so 20 ms
/// audio alone (50 packets/s) would leave video almost nothing; at 40 ms
/// libwebrtc sends about 19 a second. `None` keeps libwebrtc's 20 ms.
pub(super) fn audio_packet_ms(route: &CallRoute) -> Option<u32> {
    (route.kind == CallRouteKind::Onion || route.waits).then_some(40)
}

/// What carries the packets: the route the call's last packet took, or
/// while none did, how the peer is reached.
pub(super) fn carrier(route: &CallRoute, reach: PeerTransport) -> Carrier {
    match (route.kind, reach) {
        (CallRouteKind::Onion, _) if route.fast => Carrier::FastOnion,
        (CallRouteKind::Onion, _) => Carrier::Onion,
        (CallRouteKind::Direct, _) => Carrier::Direct,
        (CallRouteKind::Relayed, _) => Carrier::Relayed,
        (_, PeerTransport::Direct) => Carrier::Direct,
        _ => Carrier::Relayed,
    }
}

#[cfg(test)]
#[path = "carrier_tests.rs"]
mod carrier_tests;

#[cfg(all(test, feature = "native-media-tests"))]
#[path = "telemetry_tests.rs"]
mod tests;
