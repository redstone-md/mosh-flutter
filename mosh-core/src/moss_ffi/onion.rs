//! Onion routes: the owner's relay consent, and the rendezvous routes a call
//! with someone who must not learn this node's address goes over (MOSH-179).
//!
//! A rendezvous is a mailbox at a relay this node keeps a session with. Its
//! address, `<mailbox>.<relay>.<key>` in hex, names no node, and the other
//! end's packets arrive on the packet callback under its own mailbox id.
use super::*;
use crate::onion_relay::OnionRelay;
use serde::Deserialize;
use std::time::Duration;

/// One relay of an open onion route and the operator its advert declares
/// (empty when it declares none).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OnionRelayInfo {
    pub id: String,
    pub operator: String,
}

impl MossNode {
    /// Relay others' onion traffic, or stop. Moss re-announces the consent at
    /// once, and a node resumed after suspension is given it again.
    pub(crate) fn set_onion_relay(&self, relay: OnionRelay) -> Result<(), MossFfiError> {
        let operation = self
            .runtime
            .set_onion_relay
            .ok_or_else(|| MossFfiError::Symbol("Moss_SetOnionRelay".into()))?;
        self.register(
            // SAFETY: the pinned ABI takes the handle, consent 0/1 and a
            // budget, where 0 keeps the Moss default.
            |handle| {
                check_code("set_onion_relay", unsafe {
                    operation(handle, i32::from(relay.enabled()), 0)
                })
            },
            |r| r.onion_relay = Some(relay),
        )
    }

    pub(super) fn onion_calls(&self) -> Result<OnionCallSymbols, MossFfiError> {
        self.runtime
            .onion_calls
            .ok_or_else(|| MossFfiError::Symbol("Moss_OpenOnionRendezvous".into()))
    }

    /// Registers a fresh mailbox at a consenting relay and returns its
    /// address. `avoid` is the other end's address: its relay, and with
    /// `distinct` any relay of its operator, is never chosen. Blocks up to
    /// `timeout`.
    pub(crate) fn open_onion_rendezvous(
        &self,
        avoid: Option<&str>,
        distinct: bool,
        timeout: Duration,
    ) -> Result<String, MossFfiError> {
        let open = self.onion_calls()?.open_rendezvous;
        self.open_rendezvous_with("open_onion_rendezvous", avoid, |handle, avoid| {
            // SAFETY: the address to avoid lives through the call.
            unsafe { open(handle, avoid, i32::from(distinct), millis(timeout)) }
        })
    }

    /// Opens a rendezvous through `open`, given the node's handle and the
    /// address to avoid (NULL for none). Moss answers a heap string, which
    /// take_heap_string frees, or NULL for no route.
    pub(super) fn open_rendezvous_with(
        &self,
        name: &'static str,
        avoid: Option<&str>,
        open: impl FnOnce(MossHandle, *const c_char) -> *mut c_char,
    ) -> Result<String, MossFfiError> {
        let avoid = avoid.map(c_string).transpose()?;
        let handle = self.handle()?;
        let address = open(
            *handle,
            avoid.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
        );
        take_heap_string(address, &self.runtime.free).ok_or(MossFfiError::Operation {
            name,
            code: MOSS_ERR_ONION_NO_ROUTE,
        })
    }

    pub(crate) fn close_onion_rendezvous(&self, address: &str) -> Result<(), MossFfiError> {
        self.close_onion("close_onion_rendezvous", address, |s| s.close_rendezvous)
    }

    /// Closes the rendezvous at `address` and puts its relay last in this
    /// node's rendezvous picks for 10 minutes, no longer its guard
    /// (MOSH-191).
    pub(crate) fn retire_onion_rendezvous(&self, address: &str) -> Result<(), MossFfiError> {
        self.close_onion("retire_onion_rendezvous", address, |s| s.retire_rendezvous)
    }

    /// Builds and confirms the route from this node's rendezvous at `local`
    /// to the other end's at `remote`, over `relays` relays. The route is
    /// then named by `remote`'s mailbox. Blocks up to `timeout`.
    pub(crate) fn open_onion_rendezvous_route(
        &self,
        local: &str,
        remote: &str,
        relays: u8,
        distinct: bool,
        timeout: Duration,
    ) -> Result<(), MossFfiError> {
        let open = self.onion_calls()?.open_route;
        let (local, remote) = (c_string(local)?, c_string(remote)?);
        let handle = self.handle()?;
        // SAFETY: the strings live through the call, which copies them.
        check_code("open_onion_rendezvous_route", unsafe {
            open(
                *handle,
                local.as_ptr(),
                remote.as_ptr(),
                i32::from(relays),
                i32::from(distinct),
                millis(timeout),
            )
        })
    }

    /// Sends one packet over the open route named `route` without waiting
    /// for delivery.
    pub(crate) fn send_onion(&self, route: &str, payload: &[u8]) -> Result<(), MossFfiError> {
        let send = self.onion_calls()?.send;
        let route = c_string(route)?;
        let length = i32::try_from(payload.len()).map_err(|_| MossFfiError::Operation {
            name: "send_onion",
            code: MOSS_ERR_MESSAGE_TOO_LARGE,
        })?;
        let handle = self.handle()?;
        // SAFETY: the name and payload live through the call, which copies them.
        check_code("send_onion", unsafe {
            send(*handle, route.as_ptr(), payload.as_ptr(), length)
        })
    }

    pub(crate) fn close_onion_route(&self, route: &str) -> Result<(), MossFfiError> {
        self.close_onion("close_onion_route", route, |s| s.close_route)
    }

    /// The relays of the open route named `route`, in order; empty when
    /// none is open.
    pub(crate) fn onion_route_relays(&self, route: &str) -> Vec<OnionRelayInfo> {
        let Ok(relays) = self.onion_calls().map(|s| s.route_relays) else {
            return Vec::new();
        };
        let (Ok(route), Ok(handle)) = (c_string(route), self.handle()) else {
            return Vec::new();
        };
        // SAFETY: the name lives through the call; the heap string is freed
        // by take_heap_string.
        take_heap_string(
            unsafe { relays(*handle, route.as_ptr()) },
            &self.runtime.free,
        )
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
    }

    fn close_onion(
        &self,
        name: &'static str,
        target: &str,
        pick: impl FnOnce(OnionCallSymbols) -> MossCloseOnionFn,
    ) -> Result<(), MossFfiError> {
        let close = pick(self.onion_calls()?);
        let target = c_string(target)?;
        let handle = self.handle()?;
        // SAFETY: the name lives through the call, which copies it.
        check_code(name, unsafe { close(*handle, target.as_ptr()) })
    }
}

/// What Moss says when it will not put two relays of one subnet at the
/// ends of a route: "<relay> and <relay> share subnet <prefix>".
const SHARED_SUBNET: &str = " share subnet ";

/// Whether Moss refused a route for `reason`, as its two end relays share
/// a subnet.
pub(crate) fn ends_share_subnet(reason: &str) -> bool {
    reason.contains(SHARED_SUBNET)
}

/// Moss reports a rendezvous it could not open as no route.
pub(super) const MOSS_ERR_ONION_NO_ROUTE: i32 = -16;
/// A hop of an onion route failed; Moss_LastError names it and why.
pub(super) const MOSS_ERR_ONION_HOP_FAILED: i32 = -17;

pub(super) fn millis(timeout: Duration) -> i32 {
    i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX)
}
