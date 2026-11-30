//! Camera adapters publish one latest, owned I420 frame to the call owner.
use super::{
    library::{preview, Engine},
    state::State,
    types::Surface,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    sync::{Arc, Once},
    time::Instant,
};

// Desktops run the camera in a helper process; phones in the app itself.
#[cfg(any(test, target_os = "android", target_os = "ios"))]
#[path = "capture/feed.rs"]
mod feed;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[path = "capture/helper.rs"]
mod helper;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[path = "capture/mobile.rs"]
mod platform;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[path = "capture/desktop.rs"]
mod platform;
pub(crate) use platform::{Capture, Query};

/// How a running capture fares. A paused one was interrupted by the system
/// and is expected back; only a failed one turns the camera off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Health {
    Live,
    // Desktop cameras run in a helper that is never interrupted.
    #[cfg_attr(
        not(any(test, target_os = "android", target_os = "ios")),
        allow(dead_code)
    )]
    Paused,
    Failed,
}

pub(crate) struct Captured {
    pub sequence: u64,
    pub width: u32,
    pub height: u32,
    /// Packed I420 (`library::i420_size`).
    pub planes: Vec<u8>,
    pub received: Instant,
    pub source_age_ms: u32,
}

/// A capture frame with its preview already converted and fitted to the
/// local surface, so the owner does neither under the call state lock.
pub(crate) struct Prepared {
    /// The owner's capture generation the frame came from.
    pub generation: u64,
    pub frame: Arc<Captured>,
    preview: Option<(u32, u32, Vec<u8>)>,
}

impl Prepared {
    /// A frame the engine cannot convert is still sent, without a preview;
    /// the failure is logged once.
    pub fn new(generation: u64, frame: Arc<Captured>, surface: Surface) -> Self {
        static FAILED: Once = Once::new();
        let preview = preview(frame.width, frame.height, &frame.planes, surface)
            .map_err(|error| {
                FAILED.call_once(|| {
                    use crate::diagnostics_log::{kinds, write, LogLevel};
                    let message = format!("camera preview failed; sending without it: {error}");
                    write(LogLevel::Warn, kinds::CALL, "", &message);
                });
            })
            .ok();
        Self {
            generation,
            frame,
            preview,
        }
    }

    /// The encoder takes the whole capture and the window its preview, both
    /// only while the frame is under a second old. A frame the encoder
    /// refuses is not shown either, so the peer is never told of video that
    /// is not sent.
    pub fn present(self, state: &mut State, engine: Option<&Engine>) {
        let frame = &self.frame;
        if u128::from(frame.source_age_ms) + frame.received.elapsed().as_millis() >= 1000 {
            return;
        }
        if engine.is_some_and(|engine| !engine.push(frame.width, frame.height, &frame.planes)) {
            return;
        }
        if let Some((width, height, pixels)) = self.preview {
            state.present(
                width,
                height,
                &pixels,
                frame.source_age_ms,
                frame.received,
                true,
            );
        }
        state.snapshot.camera = true;
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_call::types::Context;
    use std::time::Duration;

    fn aged(received_ms: u64, source_age_ms: u32) -> Prepared {
        let frame = Captured {
            sequence: 1,
            width: 2,
            height: 2,
            planes: vec![0; 6],
            received: Instant::now() - Duration::from_millis(received_ms),
            source_age_ms,
        };
        Prepared::new(0, Arc::new(frame), Surface::default())
    }

    #[test]
    fn delayed_capture_is_not_admitted_as_live_camera_video() {
        let mut state = State {
            context: Some(Context {
                session_id: "dm".into(),
                call_id: "call".into(),
                superseded: None,
                active: false,
                caller: true,
                caller_signer: "caller".into(),
                callee_signer: None,
                peer: String::new(),
            }),
            ..Default::default()
        };
        aged(1100, 0).present(&mut state, None);
        assert!(!state.snapshot.camera);
        aged(600, 500).present(&mut state, None);
        assert!(!state.snapshot.camera);
        aged(0, 0).present(&mut state, None);
        assert!(state.snapshot.camera);
        // The fresh frame's preview needs the engine, which this test runs
        // without: `local_preview_reaches_the_window_at_its_surface_size`
        // (presentation_tests.rs) asserts that it is shown.
    }
}
