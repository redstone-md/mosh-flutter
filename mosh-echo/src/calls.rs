//! The test contact's side of a call: it answers every call with the real
//! call engine, its microphone on and no camera, and hangs up after a while.
//! The echo itself is outside this program: the host routes what the engine
//! plays into what it records.

use std::collections::HashSet;
use std::time::Duration;

use mosh_core::api::native_call::{prepare, set_choices};
use mosh_core::api::private_dm::{call_accept, call_end};
use mosh_core::conversation::now_ms;
use mosh_core::private_dm_runtime::SessionSnapshot;

/// What a chat's call needs next, by call id.
#[derive(Debug, PartialEq, Eq)]
enum Move {
    Answer(String),
    Speak(String),
    HangUp(String),
}

/// Calls this run answered, and those whose microphone it turned on. A call
/// joins a set only once its step went through, so a failed one is retried.
#[derive(Default)]
pub struct Calls {
    answered: HashSet<String>,
    speaking: HashSet<String>,
}

impl Calls {
    /// Moves the call in `chat`, if any, one step on.
    pub fn step(&mut self, chat: &SessionSnapshot, longest: Duration) -> Result<(), String> {
        let session = chat.session_id.clone();
        match self.next(chat, longest, now_ms()) {
            None => {}
            Some(Move::Answer(call)) => {
                // The engine must be up before the caller's offer arrives.
                prepare(session.clone(), call.clone(), true, false)?;
                call_accept(session, call.clone()).map_err(|error| error.to_string())?;
                self.answered.insert(call);
            }
            Some(Move::Speak(call)) => {
                // Microphone on and allowed, no camera, the default devices.
                set_choices(
                    session,
                    call.clone(),
                    true,
                    true,
                    false,
                    None,
                    None,
                    None,
                    false,
                )?;
                self.speaking.insert(call);
            }
            Some(Move::HangUp(call)) => {
                call_end(session, call, "hangup".into()).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    /// A ringing call is answered, an answered one gets the microphone, and
    /// one that has lasted `longest` by `now` is hung up.
    fn next(&self, chat: &SessionSnapshot, longest: Duration, now: u64) -> Option<Move> {
        if let Some(ringing) = &chat.pending_call {
            if !self.answered.contains(&ringing.call_id) {
                return Some(Move::Answer(ringing.call_id.clone()));
            }
        }
        let call = chat.active_call.as_ref()?;
        if !self.speaking.contains(&call.call_id) {
            return Some(Move::Speak(call.call_id.clone()));
        }
        let lasted = Duration::from_millis(now.saturating_sub(call.started_at_ms));
        (lasted >= longest).then(|| Move::HangUp(call.call_id.clone()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use mosh_core::private_dm_runtime::{ActiveCall, DmSessionState, PeerTransport, PendingCall};

    const LONGEST: Duration = Duration::from_secs(300);

    fn chat(ringing: Option<&str>, active: Option<(&str, u64)>) -> SessionSnapshot {
        SessionSnapshot {
            call_availability: None,
            deletion_summary: None,
            unread: None,
            device_revocation: None,
            history_sync: None,
            session_id: "chat".into(),
            mesh_id: String::new(),
            role: String::new(),
            display_name: String::new(),
            peer_display_name: String::new(),
            state: DmSessionState::Connected,
            transport: PeerTransport::None,
            peer_account_id: None,
            trusted: false,
            anonymous: true,
            last_connect_outcome: None,
            invite_uri: None,
            invite_available: false,
            fingerprint: String::new(),
            messages: Vec::new(),
            attachments: Vec::new(),
            mesh: None,
            events: Vec::new(),
            pending_call: ringing.map(|id| PendingCall {
                call_id: id.into(),
                superseded_call_id: None,
                from_device: String::new(),
                answer_pending: false,
            }),
            peer_typing_until_ms: None,
            outgoing_call: None,
            active_call: active.map(|(id, started_at_ms)| ActiveCall {
                call_id: id.into(),
                superseded_call_id: None,
                direction: "callee".into(),
                started_at_ms,
            }),
        }
    }

    #[test]
    fn a_ringing_call_is_answered_until_an_answer_went_through() {
        let mut calls = Calls::default();
        let ringing = chat(Some("c"), None);
        assert_eq!(
            calls.next(&ringing, LONGEST, 0),
            Some(Move::Answer("c".into()))
        );

        calls.answered.insert("c".into());
        assert_eq!(calls.next(&ringing, LONGEST, 0), None);
    }

    #[test]
    fn an_answered_call_gets_the_microphone_then_ends_when_too_long() {
        let mut calls = Calls::default();
        let active = chat(None, Some(("c", 1_000)));
        assert_eq!(
            calls.next(&active, LONGEST, 2_000),
            Some(Move::Speak("c".into()))
        );

        calls.speaking.insert("c".into());
        assert_eq!(calls.next(&active, LONGEST, 2_000), None);
        let late = 1_000 + LONGEST.as_millis() as u64;
        assert_eq!(
            calls.next(&active, LONGEST, late),
            Some(Move::HangUp("c".into()))
        );
    }

    #[test]
    fn an_ended_call_is_forgotten() {
        let mut calls = Calls::default();
        calls.answered.insert("c".into());
        calls.speaking.insert("c".into());

        calls.retain(&[chat(None, Some(("c", 0)))]);
        assert!(calls.speaking.contains("c"));

        calls.retain(&[chat(None, None)]);
        assert!(calls.answered.is_empty() && calls.speaking.is_empty());
    }
}
