use super::{
    devices::Selection,
    library::{Engine, MAX_RGBA},
    packets::Sender,
    state::State,
    types::{Binding, Choices, Context, Description, Signal, Surface},
};
use crate::private_dm_runtime::transport::{CallRoute, DmTransport};
use rand::RngCore;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(crate) struct Connection {
    pub context: Context,
    pub binding: Binding,
    pub engine: Engine,
    local: Description,
    /// The session version of the newest answer the caller took. An answer
    /// at or below it is a late copy, which the engine ignores as well.
    answered: Option<u64>,
    /// The caller's latest offer has no answer yet, so it is repeated,
    /// connected or not. ICE can connect without the answer: after a restart
    /// the caller's checks still reach the candidates the callee had, while
    /// the callee cannot check back until it hears the offer.
    unanswered: bool,
    ready: bool,
    /// The audio packet length asked for, once the route called for one
    /// (`telemetry::audio_packet_ms`); kept for the rest of the call.
    packet_ms: Option<u32>,
    candidates: Vec<String>,
    pending: Vec<String>,
    resend: Instant,
    camera_notice: CameraNotice,
    reporter: super::telemetry::Reporter,
    last_decoded: u64,
    pixels: Vec<u8>,
    /// The remote surface the engine scales decoded frames to.
    shown: Surface,
    selection: Selection,
}

// Size exception (AGENTS.md): one media connection's lifecycle as a single state machine.
impl Connection {
    /// The engine's packets travel over a link from `sender`, never through
    /// `pump`. `route` is the call's path as negotiation starts.
    pub fn new(
        context: Context,
        offer: Option<Description>,
        sender: &Sender,
        route: &CallRoute,
    ) -> Result<Self, String> {
        let mut nonce = vec![0; 16];
        rand::thread_rng().fill_bytes(&mut nonce);
        let binding = offer
            .as_ref()
            .map(|offer| offer.binding.clone())
            .or_else(|| context.binding(nonce))
            .ok_or("call is not selected")?;
        if context.binding(binding.media_session.clone()).as_ref() != Some(&binding)
            || offer
                .as_ref()
                .is_some_and(|offer| !offer.offer || context.caller)
        {
            return Err("media description does not match the selected pair".into());
        }
        let peer = context.peer.as_ref().ok_or("call has no remote account")?;
        let wire = sender.link(peer, &binding.media_session);
        let mut engine = Engine::new(&binding, context.caller, wire)?;
        let packet_ms = super::telemetry::audio_packet_ms(route);
        if let Some(ms) = packet_ms {
            engine.ask(json!({"action":"audio_packets","ms":ms}))?;
        }
        let local = parse_local(if let Some(offer) = offer {
            engine.ask(json!({"action":"remote","description":offer}))?
        } else {
            engine.ask(json!({"action":"offer"}))?
        })?;
        Ok(Self {
            unanswered: context.caller,
            context,
            binding,
            engine,
            local,
            answered: None,
            ready: false,
            packet_ms,
            candidates: Vec::new(),
            pending: Vec::new(),
            resend: Instant::now() - Duration::from_secs(2),
            camera_notice: CameraNotice::default(),
            reporter: super::telemetry::Reporter::new(),
            last_decoded: 0,
            pixels: vec![0; MAX_RGBA],
            shown: Surface::default(),
            selection: Selection::default(),
        })
    }

    pub fn apply(&mut self, signal: Signal, state: &mut State) -> Result<(), String> {
        match signal {
            Signal::Description(description) => {
                if description.binding != self.binding || description.offer == self.context.caller {
                    return Ok(());
                }
                let local = self
                    .engine
                    .ask(json!({"action":"remote","description":description}))?;
                self.adopt(local)?;
                // The caller repeats an offer until it hears back, so the
                // callee answers every one, a path of its own or not. Only
                // an answer newer than the last one settles the caller's offer.
                let version = description.session_version();
                if !self.context.caller {
                    self.announce(state);
                } else if version > self.answered {
                    self.answered = version;
                    self.unanswered = false;
                }
                self.start()?;
            }
            Signal::Candidates { nonce, candidates } if nonce == self.binding.media_session => {
                for candidate in candidates {
                    if self.pending.len() < 32 && !self.pending.contains(&candidate) {
                        self.pending.push(candidate);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.ready {
            return Ok(());
        }
        self.engine.ask(json!({"action":"start"}))?;
        self.ready = true;
        Ok(())
    }

    /// Applies the switches and, for a new pick, the audio devices. Whether
    /// the picked input is usable.
    pub fn choices(&mut self, choices: &Choices) -> Result<bool, String> {
        self.switches(choices)?;
        let engine = &mut self.engine;
        self.selection.apply(choices, || {
            let selected = select(engine, choices)?;
            Ok(["input_ok", "output_ok"].map(|ok| selected[ok].as_bool().unwrap_or(false)))
        })
    }

    /// Applies the switches and the engine's fallback for a picked device
    /// that disappeared, which the next new pick replaces.
    fn fall_back(&mut self, choices: &Choices) -> Result<(), String> {
        self.switches(choices)?;
        let engine = &mut self.engine;
        self.selection
            .fall_back(|| select(engine, choices).map(drop))
    }

    /// Tells the engine the microphone and camera switches.
    fn switches(&mut self, choices: &Choices) -> Result<(), String> {
        self.engine
            .ask(json!({"action":"choices", "microphone":choices.microphone && choices.microphone_allowed,"video":choices.camera}))
            .map(drop)
    }

    pub fn pump(
        &mut self,
        transport: &dyn DmTransport,
        sender: &Sender,
        state: &mut State,
    ) -> Result<(), String> {
        let measuring = Instant::now();
        self.reporter.update(
            &mut self.engine,
            self.context.peer.as_ref(),
            self.ready,
            transport,
            sender,
            state,
        )?;
        state.stalls.statistics.since(measuring);
        if self.reporter.take_devices_lost() {
            self.fall_back(&state.choices)?;
        }
        if self.reporter.take_ice_failure() && self.context.caller {
            self.restart_ice(state)?;
        }
        self.follow_route(state)?;
        let candidates = if self.ready {
            std::mem::take(&mut self.pending)
        } else {
            Vec::new()
        };
        let ticking = Instant::now();
        let gathered = self
            .engine
            .ask(json!({"action":"tick","candidates":candidates}))?;
        state.stalls.tick.since(ticking);
        self.gather(&gathered["candidates"]);
        let presenting = Instant::now();
        self.show_at(state.surfaces[1])?;
        self.present(state);
        state.stalls.present.since(presenting);
        if self.resend.elapsed() >= Duration::from_secs(1) {
            self.resend = Instant::now();
            if !state.snapshot.ready || self.unanswered {
                self.announce(state);
            }
        }
        if self
            .camera_notice
            .due(state.snapshot.camera, Instant::now())
        {
            state.emit(Signal::Camera {
                nonce: self.binding.media_session.clone(),
                enabled: state.snapshot.camera,
            });
        }
        Ok(())
    }

    /// A failed path never recovers without new ICE credentials. Only the
    /// caller restarts, so the two sides never restart at once.
    pub(super) fn restart_ice(&mut self, state: &mut State) -> Result<(), String> {
        use crate::diagnostics_log::{kinds, write, LogLevel};
        let session = &self.context.session_id;
        write(
            LogLevel::Info,
            kinds::CALL,
            session,
            "ICE failed; restarting it",
        );
        self.renegotiate(state)
    }

    /// A call that turns anonymous after it negotiated moves to the longer
    /// audio packets the onion needs: the caller renegotiates, and the
    /// callee takes them with the offer it answers next.
    fn follow_route(&mut self, state: &mut State) -> Result<(), String> {
        if self.packet_ms.is_some() {
            return Ok(());
        }
        let Some(ms) = super::telemetry::audio_packet_ms(&state.snapshot.route) else {
            return Ok(());
        };
        self.engine.ask(json!({"action":"audio_packets","ms":ms}))?;
        if self.context.caller {
            self.renegotiate(state)?;
        }
        // Kept only once the offer went out, so a failed restart is retried.
        self.packet_ms = Some(ms);
        Ok(())
    }

    /// Sends a restart offer: new ICE credentials and this side's current
    /// audio packet length, while the call, its tracks and DTLS stay.
    fn renegotiate(&mut self, state: &mut State) -> Result<(), String> {
        let offer = self.engine.ask(json!({"action":"restart"}))?;
        self.adopt(offer)?;
        self.unanswered = true;
        self.announce(state);
        Ok(())
    }

    /// Takes the engine's local description. A new one, a restart offer or
    /// its answer, carries new ICE credentials, so the old candidates go.
    fn adopt(&mut self, local: Value) -> Result<(), String> {
        let local = parse_local(local)?;
        if local != self.local {
            self.local = local;
            self.candidates.clear();
        }
        Ok(())
    }

    /// Keeps up to eight of the candidates the engine gathered, once each.
    fn gather(&mut self, gathered: &Value) {
        for candidate in gathered
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if self.candidates.len() < 8 && !self.candidates.iter().any(|known| known == candidate)
            {
                self.candidates.push(candidate.into());
            }
        }
    }

    /// Sends this side's description and the candidates gathered for it.
    fn announce(&self, state: &mut State) {
        state.emit(Signal::Description(self.local.clone()));
        if !self.candidates.is_empty() {
            state.emit(Signal::Candidates {
                nonce: self.binding.media_session.clone(),
                candidates: self.candidates.clone(),
            });
        }
    }

    fn show_at(&mut self, surface: Surface) -> Result<(), String> {
        if surface != self.shown {
            self.engine
                .ask(json!({"action":"surface","width":surface.width,"height":surface.height}))?;
            self.shown = surface;
        }
        Ok(())
    }

    fn present(&mut self, state: &mut State) {
        if let Some(info) = self.engine.frame(self.last_decoded, &mut self.pixels) {
            self.last_decoded = info.sequence;
            if !state.snapshot.remote_camera {
                return;
            }
            state.present(
                info.width,
                info.height,
                &self.pixels[..info.rgba_bytes as usize],
                info.age_ms,
                Instant::now(),
                false,
            );
        }
    }
}

/// When to tell the peer whether the camera sends: at once when that
/// changes, so a paused or stopped camera leaves no frozen frame there, and
/// every second in case a notice was lost.
#[derive(Default)]
struct CameraNotice {
    told: Option<(bool, Instant)>,
}

impl CameraNotice {
    fn due(&mut self, camera: bool, now: Instant) -> bool {
        let due = self.told.is_none_or(|(told, at)| {
            told != camera || now.saturating_duration_since(at) >= Duration::from_secs(1)
        });
        if due {
            self.told = Some((camera, now));
        }
        due
    }
}

fn parse_local(value: Value) -> Result<Description, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

/// Asks the engine to select the audio devices of `choices`.
fn select(engine: &mut Engine, choices: &Choices) -> Result<Value, String> {
    engine.ask(json!({"action":"select","input":choices.input,"output":choices.output}))
}

#[cfg(test)]
mod tests {
    use super::CameraNotice;
    use std::time::{Duration, Instant};

    #[test]
    fn the_peer_hears_of_a_camera_change_at_once_and_of_its_state_every_second() {
        let start = Instant::now();
        let after = |millis| start + Duration::from_millis(millis);
        let mut notice = CameraNotice::default();
        assert!(notice.due(true, start));
        assert!(!notice.due(true, after(500)));
        assert!(notice.due(false, after(510)));
        assert!(!notice.due(false, after(1000)));
        assert!(notice.due(false, after(1510)));
    }
}
