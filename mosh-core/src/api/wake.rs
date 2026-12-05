//! Waking iPhones through the build's wake service, for DMs and groups
//! alike (conversation::wake). Each runtime keeps its own chats' wake
//! state; this is where Dart reaches both. Asking never starts a runtime:
//! until something else does, nothing can be waiting in it.
//!
//! A wake for an anonymous chat or a message request, and every wake while
//! "always anonymous" is on, goes through Tor (MOSH-177): Dart sends it
//! through [`wake_tunnel`] and never directly. Such a wake waits here until
//! Tor runs, as the sender does not wait for a cold start.

use std::sync::Mutex;

use crate::contact_address::WakeRotation;
use crate::conversation::wake::preview::PreviewChat;
pub use crate::conversation::wake::WakeAddress;
use crate::conversation::wake::WakeSetup;
use crate::conversation::wake::{Wake, WakePurpose};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::private_dm_runtime::{DmTransport, TorPhase};

/// What a wake is for, as the wake service names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WakeKind {
    Message,
    Call,
    Request,
}

/// One wake for Dart to send: `kind` says what for. A message or call wake
/// names its `chat`; a call wake its `call_id`, and a message wake may
/// carry its texts sealed for the phone in `preview`. A request wake names
/// only the contact address's request handle. An `anonymous` wake goes
/// through [`wake_tunnel`], never directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeRequest {
    pub service: String,
    pub handle: String,
    pub kind: WakeKind,
    pub chat: Option<String>,
    pub call_id: Option<String>,
    pub preview: Option<String>,
    pub anonymous: bool,
}

impl WakeRequest {
    fn new(
        Wake {
            service,
            handle,
            purpose,
        }: Wake,
        anonymous: bool,
    ) -> Self {
        let (kind, chat, call_id, preview) = match purpose {
            WakePurpose::Message { chat, preview } => {
                (WakeKind::Message, Some(chat), None, preview)
            }
            WakePurpose::Call { chat, call_id } => {
                (WakeKind::Call, Some(chat), Some(call_id), None)
            }
            WakePurpose::Request => (WakeKind::Request, None, None, None),
        };
        Self {
            service,
            handle,
            kind,
            chat,
            call_id,
            preview,
            anonymous,
        }
    }
}

/// What a runtime started later learns at its start.
static SETUP: Mutex<WakeSetup> = Mutex::new(WakeSetup {
    own: None,
    service: None,
});

/// The wake setup so far, for a runtime starting now.
pub(crate) fn setup() -> WakeSetup {
    SETUP.lock().map(|setup| setup.clone()).unwrap_or_default()
}

/// This installation's wake address, announced in every chat so members
/// can wake it through their wake service. An empty handle withdraws it.
pub fn set_wake_address(service: String, handle: String) {
    let address = WakeAddress { service, handle };
    let line = if address.withdrawn() {
        "wake address withdrawn"
    } else {
        "wake address set"
    };
    dlog::write(LogLevel::Info, kinds::WAKE, "wake", line);
    update(|setup| setup.own = Some(address));
}

/// The build's wake service: members are woken only through it, whatever
/// service they announce.
pub fn set_wake_service(service: String) {
    update(|setup| setup.service = Some(service));
}

/// Changes the setup and hands it to both runtimes, if started.
fn update(change: impl FnOnce(&mut WakeSetup)) {
    let Ok(mut held) = SETUP.lock() else {
        return;
    };
    change(&mut held);
    let setup = held.clone();
    drop(held);
    super::private_dm::with_started(|runtime| runtime.set_wake(setup.clone()));
    super::private_group::with_started(|runtime| runtime.set_wake(setup));
}

/// Why this phone's wake registration or one of the app's wake syncs did
/// not finish, for the field log; never a token or a handle. A problem a
/// sync hits every tick is written once per five minutes. A finished
/// registration logs "wake address set".
pub fn note_wake_registration(problem: String) {
    dlog::write_repeating(LogLevel::Warn, kinds::WAKE, "registration", &problem);
}

/// The wakes asked for since the last call; Dart sends each to its service.
pub fn take_wake_requests() -> Vec<WakeRequest> {
    let mut wakes = super::private_dm::with_started(|runtime| {
        requests(runtime.take_wake_requests(), |wake| {
            runtime.wake_through_tor(wake)
        })
    })
    .unwrap_or_default();
    wakes.extend(
        super::private_group::with_started(|runtime| {
            requests(runtime.take_wake_requests(), |wake| {
                runtime.wake_through_tor(wake)
            })
        })
        .unwrap_or_default(),
    );
    let mut held = HELD.lock().unwrap_or_else(|error| error.into_inner());
    if wakes.is_empty() && held.is_empty() {
        return wakes;
    }
    let anonymity = super::shared_runtime::anonymity();
    let always = anonymity.settings.always_anonymous();
    for wake in &mut wakes {
        wake.anonymous |= always;
    }
    if wakes.iter().any(|wake| wake.anonymous) {
        anonymity.tor.demand();
    }
    held.release(wakes, anonymity.tor.status().phase == TorPhase::Running)
}

/// A runtime's `wakes` for Dart, each marked anonymous when the runtime
/// says it must reach the service `through_tor`.
fn requests(wakes: Vec<Wake>, through_tor: impl Fn(&Wake) -> bool) -> Vec<WakeRequest> {
    wakes
        .into_iter()
        .map(|wake| {
            let anonymous = through_tor(&wake);
            WakeRequest::new(wake, anonymous)
        })
        .collect()
}

/// A loopback port that carries one connection through Tor to the build's
/// wake service. Dart's client takes it as its proxy for an anonymous
/// wake and keeps TLS with the service, so the service never learns this
/// installation's address. An error means Tor is not running here now.
pub fn wake_tunnel() -> Result<u16, String> {
    let service = setup()
        .service
        .ok_or_else(|| "this build has no wake service".to_string())?;
    let url = url::Url::parse(&service).map_err(|error| error.to_string())?;
    let host = url.host_str().ok_or("the wake service has no host")?;
    let port = url
        .port_or_known_default()
        .ok_or("the wake service has no port")?;
    super::shared_runtime::anonymity()
        .tor
        .tunnel(host.to_string(), port)
}

static HELD: Mutex<HeldWakes> = Mutex::new(HeldWakes(Vec::new()));

/// Anonymous wakes taken while Tor was not running yet.
struct HeldWakes(Vec<WakeRequest>);

/// Wakes held past this drop the oldest: a call wake that old rings no one.
const HELD_CAP: usize = 64;

impl HeldWakes {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What may go out now: everything while Tor runs, else only the
    /// wakes that need no Tor, the others held for later.
    fn release(&mut self, wakes: Vec<WakeRequest>, tor_runs: bool) -> Vec<WakeRequest> {
        let (anonymous, direct): (Vec<_>, Vec<_>) =
            wakes.into_iter().partition(|wake| wake.anonymous);
        self.0.extend(anonymous);
        let excess = self.0.len().saturating_sub(HELD_CAP);
        self.0.drain(..excess);
        if tor_runs {
            [direct, std::mem::take(&mut self.0)].concat()
        } else {
            direct
        }
    }
}

/// What this iPhone's notification extension needs to show previews: each
/// chat with a preview key, under the name the user sees for it.
pub fn preview_chats() -> Vec<PreviewChat> {
    let mut chats =
        super::private_dm::with_started(|runtime| runtime.preview_chats()).unwrap_or_default();
    // Without the account runtime the contacts' own names stand.
    if let Ok(names) = super::conversation::names::personal_names() {
        for chat in &mut chats {
            let key = format!("dm:{}", chat.chat_id);
            if let Some(entry) = names
                .entries
                .iter()
                .find(|entry| entry.conversation_key == key)
            {
                chat.name = entry.name.clone();
            }
        }
    }
    chats.extend(
        super::private_group::with_started(|runtime| runtime.preview_chats()).unwrap_or_default(),
    );
    chats
}

/// The service refused a texts wake for `chat` to `handle` for good; its
/// texts go with the next one.
pub fn wake_refused(chat: String, handle: String) {
    super::private_dm::with_started(|runtime| runtime.wake_refused(&chat, &handle));
    super::private_group::with_started(|runtime| runtime.wake_refused(&chat, &handle));
}

/// The secret this phone joins its contact address's request handle with
/// at the wake service (ADR 0056); none before the address exists here.
/// An error means the DM runtime cannot say yet: it has not started or its
/// address book did not open.
pub fn contact_request_wake_secret() -> Result<Option<String>, String> {
    on_dm_runtime(|runtime| runtime.contact_request_wake_secret())
}

/// The request wake handles of replaced contact addresses the wake service
/// must rotate onto the current address's, so their old links wake no
/// phone and the phones under them, closed ones included, move over.
pub fn contact_wake_rotations() -> Result<Vec<WakeRotation>, String> {
    on_dm_runtime(|runtime| runtime.contact_wake_rotations())
}

/// The wake service rotated the handle of the request wake secret `from`.
pub fn contact_wake_rotated(from: String) -> Result<(), String> {
    on_dm_runtime(|runtime| runtime.contact_wake_rotated(&from))
}

/// Runs `act` on the started DM runtime; an error when it has not started.
fn on_dm_runtime<R, E: ToString>(
    act: impl FnOnce(&mut crate::private_dm_runtime::PrivateDmRuntime) -> Result<R, E>,
) -> Result<R, String> {
    super::private_dm::with_started(act)
        .ok_or_else(|| "the DM runtime has not started".to_string())?
        .map_err(|error| error.to_string())
}

/// The service no longer knows `handle`, so no chat wakes it again.
pub fn forget_wake_handle(handle: String) {
    super::private_dm::with_started(|runtime| runtime.forget_wake_handle(&handle));
    super::private_group::with_started(|runtime| runtime.forget_wake_handle(&handle));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wake(handle: &str, anonymous: bool) -> WakeRequest {
        WakeRequest {
            service: String::new(),
            handle: handle.to_string(),
            kind: WakeKind::Request,
            chat: None,
            call_id: None,
            preview: None,
            anonymous,
        }
    }

    fn handles(wakes: Vec<WakeRequest>) -> Vec<String> {
        wakes.into_iter().map(|wake| wake.handle).collect()
    }

    // The sender never asks a request wake again, so one taken while Tor
    // still starts must wait for it rather than be refused.
    #[test]
    fn an_anonymous_wake_waits_for_tor_and_a_direct_one_does_not() {
        let mut held = HeldWakes(Vec::new());
        let now = held.release(vec![wake("stranger", true), wake("friend", false)], false);
        assert_eq!(handles(now), ["friend"]);
        assert_eq!(
            handles(held.release(Vec::new(), false)),
            Vec::<String>::new()
        );
        assert_eq!(handles(held.release(Vec::new(), true)), ["stranger"]);
        assert!(held.is_empty());
    }
}
