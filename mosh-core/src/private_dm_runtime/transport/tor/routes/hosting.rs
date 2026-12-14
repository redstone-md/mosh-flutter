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
    if !shared.routes.begin_launch(room) {
        return Ok(());
    }
    match super::super::keys::nickname(room).and_then(|name| network.host(&name)) {
        Ok(hosted) => {
            shared.routes.end_launch(room, Some(hosted.service));
            tokio::spawn(accept(
                Arc::downgrade(shared),
                room.to_string(),
                hosted.incoming,
            ));
            Ok(())
        }
        Err(error) => {
            shared.routes.end_launch(room, None);
            Err(error)
        }
    }
}

impl Routes {
    /// Claims the launch of the hosted `room`'s onion service. False when
    /// the service runs, another launch holds the claim or the room is no
    /// longer hosted.
    pub(in super::super) fn begin_launch(&self, room: &str) -> bool {
        let mut inner = lock(&self.0);
        let Some(host) = inner.hosts.get_mut(room) else {
            return false;
        };
        if host.service.is_some() || host.launching {
            return false;
        }
        host.launching = true;
        true
    }

    /// Ends the claim [`Self::begin_launch`] gave, with the service the
    /// launch brought up. An engine that stopped meanwhile took the claim
    /// back, and its service is dropped here instead of kept.
    pub(in super::super) fn end_launch(&self, room: &str, service: Option<Hosting>) {
        if let Some(host) = lock(&self.0).hosts.get_mut(room) {
            if std::mem::take(&mut host.launching) {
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
