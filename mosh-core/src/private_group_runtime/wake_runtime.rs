//! What the group runtime does for every group's waking, and what the API
//! asks of it (api/wake.rs).

use super::*;
use crate::conversation::wake::RoutedWake;

impl PrivateGroupRuntime {
    /// This device's wake address, announced in every group, and the one
    /// service it wakes members through (api/wake.rs).
    pub(crate) fn set_wake(&mut self, setup: WakeSetup) {
        self.wake = setup;
    }

    /// Every group's wake work for one service turn; what changed a
    /// group's record is saved.
    pub(in crate::private_group_runtime) fn pump_wake(&mut self, now: u64) {
        self.pump_wake_on(now, crate::api::background::on_screen());
    }

    /// [`Self::pump_wake`] with Mosh on screen or not.
    pub(in crate::private_group_runtime) fn pump_wake_on(&mut self, now: u64, on_screen: bool) {
        let setup = self.wake.clone();
        let mut changed = Vec::new();
        for session in self.groups.values_mut() {
            session.pump_wake(now, &setup, on_screen);
            if std::mem::take(&mut session.wake.dirty) {
                changed.push(session.group_id.clone());
            }
        }
        for group_id in changed {
            if let Err(error) = self.groups.persist_record(&group_id, false) {
                dlog::write(
                    LogLevel::Error,
                    kinds::PERSIST,
                    &group_id,
                    &error.to_string(),
                );
            }
        }
    }

    /// The wakes asked for since the last call, for Dart to send, each
    /// marked for Tor when its group needs it.
    pub(crate) fn take_wake_requests(&mut self) -> Vec<RoutedWake> {
        let due = self
            .groups
            .values_mut()
            .flat_map(|session| std::mem::take(&mut session.wake.due))
            .collect();
        RoutedWake::mark(due, |wake| self.through_tor(wake))
    }

    /// Whether `wake` must reach the wake service through Tor: when its
    /// group goes through Tor, as a stranger is in it. A group no longer
    /// here is not risked.
    fn through_tor(&self, wake: &Wake) -> bool {
        use crate::conversation::wake::WakePurpose;
        match &wake.purpose {
            WakePurpose::Request => true,
            WakePurpose::Message { chat, .. } | WakePurpose::Call { chat, .. } => self
                .groups
                .get(chat)
                .is_none_or(|session| self.rooms.tor_only(&session.mesh_id)),
        }
    }

    /// The service refused a texts wake to `handle` in `chat` for good: the
    /// texts it carried first go with the next wake to that device.
    pub fn wake_refused(&mut self, chat: &str, handle: &str) {
        let Some(session) = self.groups.get_mut(chat) else {
            return;
        };
        let wake = &mut session.wake;
        for signer in wake.devices.with_handle(handle) {
            if let Some(texts) = wake.texts.get_mut(signer) {
                texts.give_back();
            }
        }
    }

    /// The service no longer knows `handle`: stop waking it.
    pub fn forget_wake_handle(&mut self, handle: &str) {
        for session in self.groups.values_mut() {
            if session.wake.devices.forget(handle) {
                session.wake.dirty = true;
                session.log_wake("wake service no longer knows a member handle");
            }
        }
    }

    /// The groups this device announced a preview key in, with the members
    /// whose signed previews it shows.
    pub fn preview_chats(&self) -> Vec<PreviewChat> {
        self.groups
            .values()
            .filter_map(GroupSession::preview_chat)
            .collect()
    }
}
