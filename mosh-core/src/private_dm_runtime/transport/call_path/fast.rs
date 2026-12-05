//! Routes paid with Mosh+ tokens (MOSH-180): fast relays carry such a
//! route on a budget of its own, so the call sends full video. A paid route
//! is tried first when this side holds tokens; if it cannot open, the
//! route opens as any other, so a call never fails for want of one.
//!
//! Both legs of a call need the other side's rendezvous at a fast relay,
//! and only a token holder waits at one. So a side without tokens asks,
//! and a Mosh+ side that can pay both legs gives it one route's worth for
//! this call. Which relays count as fast is Moss's to check, against the
//! certificate authority the build pins, so a gift of other tokens steers
//! the receiver to no relay of the giver's choosing.

use std::sync::{Arc, Mutex};

use super::path::{Leg, Path};
use super::{CallOnion, FastRouteError, FastTokens, PathSignal, RendezvousAddress};
use crate::account_id::AccountId;
use crate::plus::fast_tokens::FastToken;

/// The relays of a paid route, one token each. Max anonymity wants three
/// relays of distinct operators, which fast relays, all run by Mosh, cannot
/// give, so a max call is never paid.
pub(super) const FAST_RELAYS: usize = 2;

/// The largest packet a paid route carries, as Moss's
/// `MaxOnionFastPayload(2)` counts it: each layer holds a pass id.
pub(super) const FAST_PAYLOAD: usize = 1750;

/// The issuer a rendezvous should wait for: that of the tokens held, when
/// the call may be paid.
pub(super) fn rendezvous_issuer(tokens: &dyn FastTokens, max: bool) -> Option<[u8; 32]> {
    (!max).then(|| tokens.issuer(FAST_RELAYS)).flatten()
}

/// Opens a paid route to `peer`'s rendezvous at `remote`; answers whether
/// it did. Tokens no relay saw go back to the store; tokens sent along a
/// route that then broke are spent.
pub(super) fn open_paid(
    onion: &dyn CallOnion,
    tokens: &dyn FastTokens,
    peer: &AccountId,
    remote: &RendezvousAddress,
) -> bool {
    let Some(paid) = tokens.take(FAST_RELAYS) else {
        return false;
    };
    match onion.open_fast_route(peer, remote, &paid) {
        Ok(()) => true,
        Err(FastRouteError::Unpaid) => {
            tokens.restore(&paid);
            false
        }
        Err(FastRouteError::Spent(_)) => false,
    }
}

/// Tokens the other side gave for this side's leg of one call.
#[derive(Debug)]
pub(super) struct Gift(Mutex<Vec<FastToken>>);

impl Gift {
    /// A gift of one route's worth, all of one issuer; none otherwise.
    fn of(tokens: Vec<FastToken>) -> Option<Arc<Self>> {
        let issuer = tokens.first()?.key_id();
        let whole = tokens.len() == FAST_RELAYS && tokens.iter().all(|t| t.key_id() == issuer);
        whole.then(|| Arc::new(Self(Mutex::new(tokens))))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<FastToken>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl FastTokens for Gift {
    fn issuer(&self, count: usize) -> Option<[u8; 32]> {
        let held = self.held();
        (count > 0 && held.len() >= count).then(|| held[0].key_id())
    }

    fn take(&self, count: usize) -> Option<Vec<FastToken>> {
        let mut held = self.held();
        (count > 0 && held.len() >= count).then(|| held.drain(..count).collect())
    }

    fn restore(&self, tokens: &[FastToken]) {
        self.held().splice(..0, tokens.iter().cloned());
    }
}

/// What pays this side's leg: the other side's gift, else the device.
pub(super) fn payer(path: &Path, device: &Arc<dyn FastTokens>) -> Arc<dyn FastTokens> {
    match &path.gifted {
        Some(gift) => Arc::clone(gift) as Arc<dyn FastTokens>,
        None => Arc::clone(device),
    }
}

/// The other side holds no tokens for its leg. A side that can give, or
/// gave already, answers at once; any other lets the ask pass, so two sides
/// without tokens do not keep prompting each other.
pub(super) fn hear_ask(path: &mut Path, device: &dyn FastTokens) {
    if path.given.is_some() || (!path.max && device.issuer(2 * FAST_RELAYS).is_some()) {
        path.asked = true;
        path.announced = None;
    }
}

/// Takes the other side's gift when this side cannot pay its own leg. The
/// rendezvous it already holds waits at a relay chosen without tokens, so
/// it opens again for one that redeems them.
pub(super) fn accept_gift(path: &mut Path, tokens: Vec<FastToken>, device: &dyn FastTokens) {
    if path.max || path.gifted.is_some() || device.issuer(FAST_RELAYS).is_some() {
        return;
    }
    path.gifted = Gift::of(tokens);
    if path.gifted.is_some() && path.local != Leg::Idle {
        path.restart_local();
    }
}

/// What this side tells about tokens with its rendezvous: its gift when
/// the other side asked and this side can pay both legs, and that it asks
/// when it cannot pay its own. It asks once per rendezvous the other side
/// told, so a side that let the ask pass is not asked again until it opens
/// a new one.
pub(super) fn token_signals(path: &mut Path, device: &dyn FastTokens) -> Vec<PathSignal> {
    let mut signals = Vec::new();
    if path.max {
        return signals;
    }
    if std::mem::take(&mut path.asked) {
        if path.given.is_none() && device.issuer(2 * FAST_RELAYS).is_some() {
            path.given = device.take(FAST_RELAYS);
        }
        signals.extend(path.given.clone().map(PathSignal::Gift));
    }
    let can_pay = path.gifted.is_some() || device.issuer(FAST_RELAYS).is_some();
    let unasked = path.remote.is_some() && path.tokens_asked_of != path.remote;
    if matches!(path.local, Leg::Ready(_)) && !can_pay && unasked {
        path.tokens_asked_of.clone_from(&path.remote);
        signals.push(PathSignal::NeedTokens);
    }
    signals
}
