//! Brings up the onion service of a hosted contact route and keeps trying
//! until it runs.
//!
//! Two things ask for a route's service at a start: the engine going online
//! and the runtime that hosts the route. arti locks a service's state, so
//! of two launches at once the second failed with "already in use"; the
//! route's claim lets only one through. A launch that fails for another
//! reason, such as the lock an engine that just stopped has not let go of
//! yet, is tried again instead of leaving the address unreachable until the
//! next start.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use super::super::{lock, Shared};
use super::{accept, Hosting, Routes};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

#[cfg(not(test))]
const FIRST_RETRY: Duration = Duration::from_secs(2);
/// Short enough for a test to see the second attempt.
#[cfg(test)]
const FIRST_RETRY: Duration = Duration::from_millis(20);
const LAST_RETRY: Duration = Duration::from_secs(60);

/// Launches the onion service of the hosted `room` on the running engine,
/// again after a doubling pause while the launch fails. Ends once the
/// service runs, another launch has it in hand, the room is no longer
/// hosted, or the engine is not online: going online launches every hosted
/// route itself.
pub(in super::super) async fn keep_hosted(shared: Weak<Shared>, room: String) {
    let mut retry = FIRST_RETRY;
    loop {
        let Some(owner) = shared.upgrade() else {
            return;
        };
        match launch(&owner, &room) {
            Ok(()) => return,
            Err(error) => dlog::write_repeating(LogLevel::Warn, kinds::ROOM, &room, &error),
        }
        drop(owner);
        tokio::time::sleep(retry).await;
        retry = (retry * 2).min(LAST_RETRY);
    }
}

fn launch(shared: &Arc<Shared>, room: &str) -> Result<(), String> {
    let Some(network) = shared.network() else {
        return Ok(());
    };
    let Some(claim) = shared.routes.begin_launch(room) else {
        return Ok(());
    };
    match super::super::keys::nickname(room).and_then(|name| network.host(&name)) {
        Ok(hosted) => {
            shared.routes.end_launch(room, claim, Some(hosted.service));
            tokio::spawn(accept(
                Arc::downgrade(shared),
                room.to_string(),
                hosted.incoming,
            ));
            Ok(())
        }
        Err(error) => {
            shared.routes.end_launch(room, claim, None);
            Err(error)
        }
    }
}

/// One launch's hold on a route. Numbered, so a launch that outlived its
/// engine cannot end the claim of the launch a restarted engine began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) struct Claim(u64);

impl Claim {
    fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed))
    }
}

impl Routes {
    /// Claims the launch of the hosted `room`'s onion service. None when
    /// the service runs, another launch holds the claim or the room is no
    /// longer hosted.
    pub(in super::super) fn begin_launch(&self, room: &str) -> Option<Claim> {
        let mut inner = lock(&self.0);
        let host = inner.hosts.get_mut(room)?;
        if host.service.is_some() || host.launching.is_some() {
            return None;
        }
        let claim = Claim::next();
        host.launching = Some(claim);
        Some(claim)
    }

    /// Ends the `claim` [`Self::begin_launch`] gave, with the service the
    /// launch brought up. An engine that stopped meanwhile took the claim
    /// back, and its service is dropped here instead of kept, whether or
    /// not another launch has claimed the route since.
    pub(in super::super) fn end_launch(&self, room: &str, claim: Claim, service: Option<Hosting>) {
        if let Some(host) = lock(&self.0).hosts.get_mut(room) {
            if host.launching == Some(claim) {
                host.launching = None;
                host.service = service;
            }
        }
    }

    /// Whether the hosted `room`'s onion service is up.
    #[cfg(test)]
    pub(in super::super) fn serves(&self, room: &str) -> bool {
        lock(&self.0)
            .hosts
            .get(room)
            .is_some_and(|host| host.service.is_some())
    }
}
