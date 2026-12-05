use crate::private_dm_runtime::transport::{CallRoute, PathSignal};
use flutter_rust_bridge::frb;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub session_id: String,
    pub call_id: String,
    pub caller: String,
    pub callee: String,
    pub media_session: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Description {
    pub binding: Binding,
    pub offer: bool,
    pub parameters: Vec<u8>,
}

impl Description {
    /// The session version in the SDP origin line, `o=- <id> <version> ...`.
    /// It grows with each description a side makes, which tells a late copy
    /// from the next one; the engine orders remote descriptions the same way.
    pub(crate) fn session_version(&self) -> Option<u64> {
        let sdp = std::str::from_utf8(&self.parameters).ok()?;
        let origin = sdp.lines().find_map(|line| line.strip_prefix("o="))?;
        origin.split_whitespace().nth(2)?.parse().ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Signal {
    Description(Description),
    Candidates {
        nonce: Vec<u8>,
        candidates: Vec<String>,
    },
    Camera {
        nonce: Vec<u8>,
        enabled: bool,
    },
    /// Where to send this side's media when the call must not show its
    /// address, or its node once its user agreed to go direct (MOSH-179).
    Path(PathSignal),
}

impl Signal {
    pub fn bounded(&self) -> bool {
        match self {
            Self::Description(description) => {
                description.parameters.len() <= 16_384
                    && description.binding.media_session.len() == 16
            }
            Self::Candidates { nonce, candidates } => {
                nonce.len() == 16
                    && candidates.len() <= 8
                    && candidates.iter().all(|candidate| candidate.len() <= 2048)
            }
            Self::Camera { nonce, .. } => nonce.len() == 16,
            Self::Path(PathSignal::Onion(_)) => true,
            Self::Path(PathSignal::Direct(node)) => node.node.len() <= 128,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Context {
    pub session_id: String,
    pub call_id: String,
    pub superseded: Option<String>,
    pub active: bool,
    pub caller: bool,
    pub caller_signer: String,
    pub callee_signer: Option<String>,
    /// The other device's account, once an authenticated control named it.
    pub peer: Option<crate::account_id::AccountId>,
}

impl Context {
    pub fn binding(&self, nonce: Vec<u8>) -> Option<Binding> {
        self.active.then_some(Binding {
            session_id: self.session_id.clone(),
            call_id: self.call_id.clone(),
            caller: self.caller_signer.clone(),
            callee: self.callee_signer.clone()?,
            media_session: nonce,
        })
    }

    /// Whether this is the call `old` was, under its id or one that
    /// superseded it.
    pub fn continues(&self, old: &Context) -> bool {
        old.session_id == self.session_id
            && (old.call_id == self.call_id || self.superseded.as_ref() == Some(&old.call_id))
    }

    pub fn matches(&self, session: &str, call: &str) -> bool {
        self.session_id == session
            && (self.call_id == call || self.superseded.as_deref() == Some(call))
    }
}

#[frb(non_opaque)]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    #[serde(default = "stable_device")]
    pub stable: bool,
}
fn stable_device() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choices {
    pub microphone: bool,
    pub microphone_allowed: bool,
    pub camera: bool,
    pub input: Option<String>,
    pub output: Option<String>,
    pub camera_id: Option<String>,
}

#[frb(non_opaque)]
#[derive(Clone, Debug, Default, Serialize)]
pub struct Snapshot {
    pub session_id: String,
    pub call_id: String,
    pub ready: bool,
    pub microphone: bool,
    pub microphone_requested: bool,
    pub microphone_available: bool,
    pub camera: bool,
    pub camera_requested: bool,
    pub camera_starting: bool,
    pub camera_failed: bool,
    pub remote_camera: bool,
    pub reconnecting: bool,
    pub failed: bool,
    pub encoder: Option<String>,
    pub codec: Option<String>,
    pub video_width: u32,
    pub video_height: u32,
    pub video_fps: f64,
    pub packets_dropped: u64,
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    pub cameras: Vec<Device>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub camera_id: Option<String>,
    /// The size of the frame each lane shows; zero without one.
    pub local_video: Surface,
    pub remote_video: Surface,
    /// What carries the call's media, from what took its last packet.
    pub route: CallRoute,
}

impl Snapshot {
    pub(crate) fn video(&mut self, local: bool) -> &mut Surface {
        if local {
            &mut self.local_video
        } else {
            &mut self.remote_video
        }
    }
}

/// The device pixels one video surface of the call view shows. Zero until
/// the view reports it; the engine's `Surface` shares this layout.
#[frb(non_opaque)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
}
