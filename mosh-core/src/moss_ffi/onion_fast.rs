//! Routes paid with tokens at Moss fast relays (MOSH-180): a rendezvous
//! at a relay that redeems the caller's tokens, and a route that pays each
//! of its relays one.
use super::onion::{millis, MOSS_ERR_ONION_NO_ROUTE};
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
    /// one in order. [`unpaid`] tells an error no relay saw a token for.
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

/// Whether no token left this node: the paid open never reached Moss
/// (no symbol, no node, a bad string), or Moss found no route through
/// relays that redeem the tokens. Any other failure came after the probe
/// carried them.
pub(crate) fn unpaid(error: &MossFfiError) -> bool {
    !matches!(
        error,
        MossFfiError::Operation { name: PAID_ROUTE, code } if *code != MOSS_ERR_ONION_NO_ROUTE
    )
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
        assert!(!unpaid(&moss(-1)), "the probe carried the tokens");
        assert!(unpaid(&moss(MOSS_ERR_ONION_NO_ROUTE)));
        assert!(unpaid(&MossFfiError::Symbol(
            "Moss_OpenOnionFastRendezvous".into()
        )));
        assert!(unpaid(&MossFfiError::Operation {
            name: "moss_handle",
            code: -1
        }));
    }
}
