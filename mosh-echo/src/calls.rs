//! The test contact's side of a call: it answers every call with the real
//! call engine, its microphone on and no camera, and hangs up after a while.
//! The echo itself is outside this program: the host routes what the engine
//! plays into what it records.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mosh_core::api::native_call::{prepare, set_choices};
use mosh_core::api::private_dm::{call_accept, call_end};
use mosh_core::private_dm_runtime::SessionSnapshot;

/// Calls this run answered, and those whose microphone it turned on.
#[derive(Default)]
pub struct Calls {
    answered: HashSet<String>,
    speaking: HashSet<String>,
}

impl Calls {
    /// Moves the call in `chat`, if any, one step on.
    pub fn step(&mut self, chat: &SessionSnapshot, longest: Duration) -> Result<(), String> {
        let session = &chat.session_id;
        if let Some(ringing) = &chat.pending_call {
            if self.answered.insert(ringing.call_id.clone()) {
                // The engine must be up before the caller's offer arrives.
                prepare(session.clone(), ringing.call_id.clone(), true, false)?;
                call_accept(session.clone(), ringing.call_id.clone()).map_err(|e| e.to_string())?;
            }
        }
        let Some(call) = &chat.active_call else {
            return Ok(());
        };
        if !self.speaking.contains(&call.call_id) {
            let (session, id) = (session.clone(), call.call_id.clone());
            set_choices(session, id, true, true, false, None, None, None, false)?;
            self.speaking.insert(call.call_id.clone());
        }
        if lasted(call.started_at_ms) >= longest {
            call_end(session.clone(), call.call_id.clone(), "hangup".into())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Forgets calls no chat shows any more.
    pub fn retain(&mut self, chats: &[SessionSnapshot]) {
        let live: HashSet<&str> = chats
            .iter()
            .flat_map(|chat| {
                let ringing = chat.pending_call.as_ref().map(|call| call.call_id.as_str());
                let active = chat.active_call.as_ref().map(|call| call.call_id.as_str());
                ringing.into_iter().chain(active)
            })
            .collect();
        self.answered.retain(|id| live.contains(id.as_str()));
        self.speaking.retain(|id| live.contains(id.as_str()));
    }
}

/// How long a call that went active at `started_at_ms` has lasted.
fn lasted(started_at_ms: u64) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    now.saturating_sub(Duration::from_millis(started_at_ms))
}
