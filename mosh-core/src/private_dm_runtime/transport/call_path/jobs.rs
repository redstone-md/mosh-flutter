//! The blocking work of a call path: opening a rendezvous or a route runs
//! as a job off the paths' lock (on a thread of its own outside tests) and
//! writes back what came of it. A result for a leg that started over
//! meanwhile is dropped.

use std::collections::HashMap;
use std::sync::{Arc, MutexGuard};

use super::fast::{open_paid, rendezvous_issuer};
use super::path::Path;
use super::paths::Table;
use crate::account_id::AccountId;
use crate::diagnostics_log::{kinds, write_repeating, LogLevel};
use crate::private_dm_runtime::transport::routed::Clock;
use crate::private_dm_runtime::transport::{CallOnion, FastTokens, RendezvousAddress};

pub(super) type Job = Box<dyn FnOnce() + Send>;

/// The leg a job opens.
#[derive(Clone, Copy)]
pub(super) enum Side {
    Local,
    Route,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Local => "rendezvous",
            Self::Route => "route",
        }
    }
}

/// What a job needs to do its work and write back what came of it.
pub(super) struct JobContext {
    pub paths: Table,
    pub onion: Arc<dyn CallOnion>,
    pub tokens: Arc<dyn FastTokens>,
    pub peer: AccountId,
    pub side: Side,
    pub generation: u64,
    pub max: bool,
    /// What a refusal is timed by.
    pub clock: Clock,
}

impl JobContext {
    /// Writes into the call's path unless its leg started over. Answers
    /// whether the call is still on at all.
    fn update(&self, write: impl FnOnce(&mut Path)) -> bool {
        let mut paths = lock(&self.paths);
        let Some(path) = paths.get_mut(&self.peer) else {
            return false;
        };
        if path.generation(self.side) == self.generation {
            write(path);
        }
        true
    }
}

pub(super) fn open_rendezvous(job: JobContext, avoid: Option<RendezvousAddress>) -> Job {
    Box::new(move || {
        let issuer = rendezvous_issuer(job.tokens.as_ref(), job.max);
        let opened = job
            .onion
            .open_rendezvous(&job.peer, avoid.as_ref(), job.max, issuer);
        if let Err(error) = &opened {
            log_refusal(job.side, error);
        }
        let now = (job.clock)();
        let ongoing = job.update(|path| {
            path.rendezvous_opened(opened.clone().ok(), now);
        });
        if !ongoing && opened.is_ok() {
            job.onion.close(&job.peer);
        }
    })
}

/// Runs `open`, which opens the next rendezvous of a call where nothing
/// from the peer arrived. With `retires`, the current one is retired first,
/// so its relay goes last in that pick.
pub(super) fn renew_rendezvous(
    onion: Arc<dyn CallOnion>,
    peer: AccountId,
    retires: bool,
    open: Job,
) -> Job {
    Box::new(move || {
        let message = match retires {
            true => "nothing arrived at the call rendezvous; its relay retired",
            false => "nothing arrived at the call rendezvous; renewed at its relay",
        };
        write_repeating(LogLevel::Warn, kinds::CALL, "", message);
        if retires {
            onion.retire_rendezvous(&peer);
        }
        open();
    })
}

/// Opens the route, paid with tokens when the call may be and the device
/// holds them, else as any other.
pub(super) fn open_route(job: JobContext, remote: RendezvousAddress) -> Job {
    Box::new(move || {
        let paid =
            !job.max && open_paid(job.onion.as_ref(), job.tokens.as_ref(), &job.peer, &remote);
        let opened = match paid {
            true => Ok(()),
            false => job.onion.open_route(&job.peer, &remote, job.max),
        };
        if let Err(refusal) = &opened {
            log_refusal(job.side, &refusal.reason);
        }
        let hops = opened.map(|()| job.onion.route(&job.peer));
        let now = (job.clock)();
        job.update(|path| path.route_opened(hops, paid, now));
    })
}

/// Why Moss would not open a leg, which opens again every few seconds:
/// the same reason is written once in a while, not on every try.
pub(super) fn log_refusal(side: Side, reason: &str) {
    let message = format!("call {} not opened: {reason}", side.name());
    write_repeating(LogLevel::Warn, kinds::CALL, "", &message);
}

pub(super) fn lock(paths: &Table) -> MutexGuard<'_, HashMap<AccountId, Path>> {
    paths.lock().unwrap_or_else(|error| error.into_inner())
}

/// Tests run jobs in place, so a test sees their outcome at once.
#[cfg(test)]
pub(super) fn run(job: Job) {
    job();
}

#[cfg(not(test))]
pub(super) fn run(job: Job) {
    if let Err(error) = std::thread::Builder::new()
        .name("mosh-call-path".into())
        .spawn(job)
    {
        crate::diagnostics_log::write(
            LogLevel::Error,
            kinds::CALL,
            "",
            &format!("call path job not started: {error}"),
        );
    }
}
