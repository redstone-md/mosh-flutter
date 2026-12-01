//! Short admission gates linearize cancellation without holding locks during sends.
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Execution {
    generation: u64,
    active: u32,
}

/// The execution generation every permit was issued under, the sends it has
/// admitted, and whether history work may run at all. The process has one,
/// `EXECUTION`.
pub(super) struct ExecutionGate {
    state: Mutex<Execution>,
    allowed: fn() -> bool,
}

static EXECUTION: ExecutionGate =
    ExecutionGate::new(crate::api::background::history_execution_allowed);

#[derive(Default)]
pub(crate) struct DispatchGeneration(Arc<Mutex<u64>>);

pub(crate) struct DispatchPermit {
    gate: &'static ExecutionGate,
    owner: Arc<Mutex<u64>>,
    owner_generation: u64,
    execution_generation: u64,
}

impl ExecutionGate {
    const fn new(allowed: fn() -> bool) -> Self {
        Self {
            state: Mutex::new(Execution {
                generation: 0,
                active: 0,
            }),
            allowed,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Execution> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn cancel(&self) {
        let mut execution = self.state();
        execution.generation = execution.generation.wrapping_add(1);
    }

    fn active_sends(&self) -> u32 {
        self.state().active
    }
}

impl DispatchGeneration {
    pub(crate) fn permit(&self) -> DispatchPermit {
        self.permit_under(&EXECUTION)
    }

    fn permit_under(&self, gate: &'static ExecutionGate) -> DispatchPermit {
        let execution = gate.state();
        let generation = self.0.lock().unwrap_or_else(|p| p.into_inner());
        DispatchPermit {
            gate,
            owner: Arc::clone(&self.0),
            owner_generation: *generation,
            execution_generation: execution.generation,
        }
    }

    pub(crate) fn invalidate(&self) {
        let mut generation = self.0.lock().unwrap_or_else(|p| p.into_inner());
        *generation = generation.wrapping_add(1);
    }
}

impl DispatchPermit {
    pub(super) fn is_current(&self) -> bool {
        let execution = self.gate.state();
        let generation = self.owner.lock().unwrap_or_else(|p| p.into_inner());
        *generation == self.owner_generation
            && execution.generation == self.execution_generation
            && (self.gate.allowed)()
    }

    pub(super) fn claim(&self) -> Option<ActiveSend> {
        let mut execution = self.gate.state();
        let generation = self.owner.lock().unwrap_or_else(|p| p.into_inner());
        if *generation != self.owner_generation
            || execution.generation != self.execution_generation
            || !(self.gate.allowed)()
        {
            return None;
        }
        execution.active += 1;
        Some(ActiveSend(self.gate))
    }
}

pub(super) struct ActiveSend(&'static ExecutionGate);
impl Drop for ActiveSend {
    fn drop(&mut self) {
        self.0.state().active -= 1;
    }
}

pub(super) fn cancel() {
    EXECUTION.cancel();
}

pub(crate) fn active_sends() -> u32 {
    EXECUTION.active_sends()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moss_ffi::MOSS_TEST_LOCK;

    // The process-wide gate behind `permit`, `cancel` and `active_sends`,
    // which no other test reaches. Other runtimes' history sends share it,
    // so this takes their lock.
    #[test]
    fn the_process_gate_cancels_pending_permits_without_waiting_for_a_send() {
        let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let owner = DispatchGeneration::default();
        let pending = owner.permit();
        let active = owner.permit().claim().expect("an admitted send");
        assert!(active_sends() >= 1);
        cancel();
        assert!(pending.claim().is_none());
        assert!(
            active_sends() >= 1,
            "already admitted sends remain visibly draining"
        );
        drop(active);
    }

    mod claim {
        use super::*;

        #[test]
        fn a_permit_issued_before_the_owner_was_invalidated() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let owner = DispatchGeneration::default();
            let permit = owner.permit_under(&GATE);
            owner.invalidate();

            assert!(permit.claim().is_none());
        }

        #[test]
        fn a_permit_issued_before_execution_was_cancelled() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let permit = DispatchGeneration::default().permit_under(&GATE);
            GATE.cancel();

            assert!(permit.claim().is_none());
        }

        #[test]
        fn a_permit_while_history_work_is_not_allowed() {
            static GATE: ExecutionGate = ExecutionGate::new(|| false);
            let permit = DispatchGeneration::default().permit_under(&GATE);

            assert!(permit.claim().is_none());
        }

        #[test]
        fn a_current_permit() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let send = DispatchGeneration::default().permit_under(&GATE).claim();
            let admitted = (send.is_some(), GATE.active_sends());
            drop(send);

            assert_eq!(admitted, (true, 1));
        }

        // Cancelling stops what has not started without waiting for a send.
        #[test]
        fn an_admitted_send_after_execution_was_cancelled() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let send = DispatchGeneration::default().permit_under(&GATE).claim();
            GATE.cancel();
            let draining = GATE.active_sends();
            drop(send);

            assert_eq!(draining, 1);
        }

        #[test]
        fn an_admitted_send_once_it_ends() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            drop(DispatchGeneration::default().permit_under(&GATE).claim());

            assert_eq!(GATE.active_sends(), 0);
        }

        #[test]
        fn a_new_permit_after_the_owner_was_invalidated() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let owner = DispatchGeneration::default();
            owner.invalidate();

            assert!(owner.permit_under(&GATE).claim().is_some());
        }

        #[test]
        fn a_new_permit_after_execution_was_cancelled() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            GATE.cancel();

            assert!(DispatchGeneration::default()
                .permit_under(&GATE)
                .claim()
                .is_some());
        }
    }

    mod is_current {
        use super::*;

        #[test]
        fn a_fresh_permit() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            assert!(DispatchGeneration::default()
                .permit_under(&GATE)
                .is_current());
        }

        #[test]
        fn a_permit_issued_before_the_owner_was_invalidated() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let owner = DispatchGeneration::default();
            let permit = owner.permit_under(&GATE);
            owner.invalidate();

            assert!(!permit.is_current());
        }

        #[test]
        fn a_permit_issued_before_execution_was_cancelled() {
            static GATE: ExecutionGate = ExecutionGate::new(|| true);
            let permit = DispatchGeneration::default().permit_under(&GATE);
            GATE.cancel();

            assert!(!permit.is_current());
        }

        #[test]
        fn a_permit_while_history_work_is_not_allowed() {
            static GATE: ExecutionGate = ExecutionGate::new(|| false);
            assert!(!DispatchGeneration::default()
                .permit_under(&GATE)
                .is_current());
        }
    }
}
