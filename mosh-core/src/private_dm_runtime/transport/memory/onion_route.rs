//! Routes on the test net's onion, opened and confirmed as Moss does: no
//! two relays of one subnet at the ends, and a probe that must cross every
//! relay to the remote mailbox, waited for up to `ROUTE_TIMEOUT`.
use super::*;
use crate::private_dm_runtime::transport::call_path::ROUTE_TIMEOUT;

impl OnionNet {
    pub(super) fn open_route(
        &mut self,
        owner: &str,
        peer: &AccountId,
        remote: &RendezvousAddress,
        max: bool,
    ) -> Result<(), RouteRefusal> {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        let local = self
            .calls
            .get(&key)
            .and_then(|call| call.local.clone())
            .ok_or("no rendezvous for this call")?;
        if self.broken || !self.mailboxes.contains_key(remote.mailbox()) {
            return Err("the route did not confirm".into());
        }
        let first = self.relay(local.relay()).ok_or("unknown relay")?;
        let last = self.relay(remote.relay()).ok_or("unknown relay")?;
        if self.share_subnet(&first.id, &last.id) {
            return Err(RouteRefusal {
                reason: "the route's ends share subnet".into(),
                shared_subnet: true,
            });
        }
        let mut route = vec![first.clone()];
        if max {
            let middle = self
                .relays
                .iter()
                .find(|hop| hop.operator != first.operator && hop.operator != last.operator)
                .filter(|_| first.operator != last.operator)
                .ok_or("no relays of three operators")?;
            route.push(middle.clone());
        }
        route.push(last);
        self.confirm(owner, &route)?;
        let call = self.calls.entry(key).or_default();
        call.remote = Some(remote.clone());
        call.route = route;
        call.signer = local.mailbox().to_owned();
        Ok(())
    }

    /// Sends `owner`'s probe over `route`, which a silent relay or a deaf
    /// last one drops as it drops packets; the net's time moves on while
    /// the probe is awaited.
    fn confirm(&mut self, owner: &str, route: &[OnionHop]) -> Result<(), String> {
        let dropped = route.iter().any(|hop| self.silent.contains(&hop.id))
            || route.last().is_some_and(|hop| self.deaf.contains(&hop.id));
        let lost = self.lose_probe.remove(owner) || dropped;
        if let Some(pass) = &self.pass {
            pass(if lost { ROUTE_TIMEOUT } else { self.confirm_in });
        }
        match lost {
            true => Err("the route did not confirm".into()),
            false => Ok(()),
        }
    }

    pub(super) fn redeems(&self, relay: &str, issuer: &[u8]) -> bool {
        self.fast
            .get(relay)
            .is_some_and(|fast| fast.issuer == issuer)
    }

    /// Opens a route through both rendezvous relays, each paid one token, as
    /// Moss refuses one: unpaid unless both redeem the tokens' issuer,
    /// spent when a relay already took its token, and kept by a full relay,
    /// which refuses before it takes one.
    pub(super) fn open_fast_route(
        &mut self,
        owner: &str,
        peer: &AccountId,
        remote: &RendezvousAddress,
        tokens: &[FastToken],
    ) -> Result<(), FastRouteError> {
        let key = (owner.to_owned(), peer.as_str().to_owned());
        let local = self.calls.get(&key).and_then(|call| call.local.clone());
        let relays = [
            local.as_ref().map(RendezvousAddress::relay),
            Some(remote.relay()),
        ];
        let paid = tokens.len() == relays.len()
            && relays.iter().zip(tokens).all(|(relay, token)| {
                let issuer = token.as_bytes().get(KEY_ID).unwrap_or_default();
                relay.is_some_and(|relay| self.redeems(relay, issuer))
            });
        if !paid || self.broken {
            return Err(FastRouteError::Unpaid);
        }
        for (index, (relay, token)) in relays.into_iter().flatten().zip(tokens).enumerate() {
            let fast = self.fast.get_mut(relay).ok_or(FastRouteError::Unpaid)?;
            if fast.full {
                return Err(FastRouteError::Spent {
                    reason: "over its bandwidth limit".into(),
                    kept: Some(index),
                });
            }
            if !fast.spent.insert(token.as_bytes().to_vec()) {
                return Err(FastRouteError::spent("refused the token"));
            }
        }
        self.open_route(owner, peer, remote, false)
            .map_err(|refusal| FastRouteError::spent(refusal.reason))
    }
}
