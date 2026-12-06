//! Routes paid with tokens at Moss fast relays (MOSH-180): a rendezvous
//! at a relay that redeems the caller's tokens, and a route that pays each
//! of its relays one.
use super::onion::{millis, MOSS_ERR_ONION_HOP_FAILED, MOSS_ERR_ONION_NO_ROUTE};
use super::*;
use std::time::Duration;

const PAID_ROUTE: &str = "open_onion_paid_route";

impl MossNode {
    fn fast_routes(&self) -> Result<FastRouteSymbols, MossFfiError> {
        self.onion_calls()?
            .fast
            .ok_or_else(|| MossFfiError::Symbol("Moss_OpenOnionFastRendezvous".into()))
    }

    /// `open_onion_rendezvous` for a caller holding tokens of the issuer
    /// `issuer` names: it waits at a relay that redeems them when one is
    /// known.
    pub(crate) fn open_onion_fast_rendezvous(
        &self,
        avoid: Option<&str>,
        distinct: bool,
        issuer: &[u8; 32],
        timeout: Duration,
    ) -> Result<String, MossFfiError> {
        let open = self.fast_routes()?.open_rendezvous;
        let avoid = avoid.map(c_string).transpose()?;
        let issuer = c_string(&hex::encode(issuer))?;
        let handle = self.handle()?;
        // SAFETY: the strings live through the call; Moss returns a heap
        // string or NULL, which take_heap_string frees.
        let address = unsafe {
            open(
                *handle,
                avoid.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
                i32::from(distinct),
                issuer.as_ptr(),
                millis(timeout),
            )
        };
        take_heap_string(address, &self.runtime.free).ok_or(MossFfiError::Operation {
            name: "open_onion_fast_rendezvous",
            code: MOSS_ERR_ONION_NO_ROUTE,
        })
    }

    /// `open_onion_rendezvous_route` over one relay per token, each paid
    /// one in order. [`unspent_tokens`] tells what a failure cost.
    pub(crate) fn open_onion_paid_route(
        &self,
        local: &str,
        remote: &str,
        tokens: &[&[u8]],
        timeout: Duration,
    ) -> Result<(), MossFfiError> {
        let open = self.fast_routes()?.open_route;
        let relays = i32::try_from(tokens.len()).unwrap_or(i32::MAX);
        let paid: Vec<String> = tokens.iter().map(hex::encode).collect();
        let (local, remote) = (c_string(local)?, c_string(remote)?);
        let paid = c_string(&paid.join(","))?;
        let handle = self.handle()?;
        // SAFETY: the strings live through the call, which copies them.
        check_code(PAID_ROUTE, unsafe {
            open(
                *handle,
                local.as_ptr(),
                remote.as_ptr(),
                relays,
                0,
                paid.as_ptr(),
                millis(timeout),
            )
        })
    }
}

/// Which tokens of a failed paid open never left this node for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnspentTokens {
    /// The open never reached Moss (no symbol, no node, a bad string), or
    /// Moss found no route through relays that redeem the tokens.
    All,
    /// The relay at this index, in route order, refused over its
    /// bandwidth limit before taking its token; those before it took
    /// theirs.
    One(usize),
    /// The probe carried the tokens before the route broke.
    None,
}

/// What a failed paid open cost, from its `error` and the reason Moss gave
/// for it (`Moss_LastError`), which names a hop that failed as "onion relay
/// <hop> of <relays> <why>".
pub(crate) fn unspent_tokens(error: &MossFfiError, reason: Option<&str>) -> UnspentTokens {
    let MossFfiError::Operation {
        name: PAID_ROUTE,
        code,
    } = *error
    else {
        return UnspentTokens::All;
    };
    match code {
        MOSS_ERR_ONION_NO_ROUTE => UnspentTokens::All,
        MOSS_ERR_ONION_HOP_FAILED => reason
            .and_then(relay_over_limit)
            .map_or(UnspentTokens::None, UnspentTokens::One),
        _ => UnspentTokens::None,
    }
}

/// The index of the relay a hop failure names as over its bandwidth limit.
fn relay_over_limit(reason: &str) -> Option<usize> {
    let (_, hop) = reason.split_once("onion relay ")?;
    let (hop, rest) = hop.split_once(" of ")?;
    let (_, why) = rest.split_once(' ')?;
    if why != "over its bandwidth limit" {
        return None;
    }
    hop.parse::<usize>().ok()?.checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failure_moss_returned_after_the_probe_spends_tokens() {
        let moss = |code| MossFfiError::Operation {
            name: PAID_ROUTE,
            code,
        };
        let spent = |code, reason| unspent_tokens(&moss(code), reason);
        assert_eq!(
            spent(-1, None),
            UnspentTokens::None,
            "the probe carried them"
        );
        assert_eq!(spent(MOSS_ERR_ONION_NO_ROUTE, None), UnspentTokens::All);
        let full = Some("onion relay 2 of 2 over its bandwidth limit");
        assert_eq!(
            spent(MOSS_ERR_ONION_HOP_FAILED, full),
            UnspentTokens::One(1)
        );
        assert_eq!(spent(-1, full), UnspentTokens::None, "not a hop failure");
        let refused = Some("onion relay 1 of 2 refused the token");
        assert_eq!(
            spent(MOSS_ERR_ONION_HOP_FAILED, refused),
            UnspentTokens::None
        );
        assert_eq!(spent(MOSS_ERR_ONION_HOP_FAILED, None), UnspentTokens::None);
        let symbol = MossFfiError::Symbol("Moss_OpenOnionFastRendezvous".into());
        assert_eq!(unspent_tokens(&symbol, None), UnspentTokens::All);
        let handle = MossFfiError::Operation {
            name: "moss_handle",
            code: -1,
        };
        assert_eq!(unspent_tokens(&handle, None), UnspentTokens::All);
    }
}
