//! The call's media path as the transport decides it (MOSH-179): what the
//! two sides tell each other about it travels with the call's signals, and
//! the snapshot shows the path that carried the last packet.
use super::{state::State, types::Signal};
use crate::account_id::AccountId;
use crate::private_dm_runtime::transport::{CallRoute, CallRouteKind, DmTransport, PeerTransport};

/// The counterpart of the call whose path the transport keeps.
#[derive(Default)]
pub(super) struct CallPath {
    peer: Option<AccountId>,
}

impl CallPath {
    /// Hands the path signals the other side sent to the transport, tells
    /// it what the transport wants told, and shows the route. A call that
    /// ended or changed counterpart is ended in the transport.
    pub fn step(&mut self, state: &mut State, transport: &dyn DmTransport) {
        let context = state.context.as_ref().filter(|context| context.active);
        let peer = context.and_then(|context| context.peer.clone());
        let paths = transport.call_paths();
        if self.peer != peer {
            if let (Some(old), Some(paths)) = (&self.peer, paths) {
                paths.end_call(old);
            }
            self.peer.clone_from(&peer);
        }
        let Some(peer) = peer else {
            state
                .inbound
                .retain(|signal| !matches!(signal, Signal::Path(_)));
            return;
        };
        let Some(paths) = paths else {
            state.snapshot.route = reached(transport.reach(&peer));
            return;
        };
        let (told, others) = state
            .inbound
            .drain(..)
            .partition::<Vec<_>, _>(|signal| matches!(signal, Signal::Path(_)));
        state.inbound.extend(others);
        for signal in told {
            if let Signal::Path(signal) = signal {
                paths.receive_call(&peer, signal);
            }
        }
        for signal in paths.step_call(&peer) {
            state.emit(Signal::Path(signal));
        }
        state.snapshot.route = paths.call_route(&peer);
    }
}

/// The route of a transport that decides no paths: whatever reaches the peer.
fn reached(reach: PeerTransport) -> CallRoute {
    let kind = match reach {
        PeerTransport::Direct => CallRouteKind::Direct,
        PeerTransport::Relayed => CallRouteKind::Relayed,
        _ => CallRouteKind::Connecting,
    };
    CallRoute {
        kind,
        ..CallRoute::default()
    }
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
