//! Routes paid with Mosh+ tokens (MOSH-180): fast relays carry such a
//! route on a budget of its own, so the call sends full video. A paid route
//! is tried first when this device holds tokens; if it cannot open, the
//! route opens as any other, so a call never fails for want of one.

use super::{CallOnion, FastRouteError, FastTokens, RendezvousAddress};
use crate::account_id::AccountId;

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
