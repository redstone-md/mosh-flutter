//! Calls whose routes Mosh+ tokens pay for (MOSH-180): a side that pays
//! every relay of its route sends full video, any other keeps the onion's
//! cap, and a route that cannot be paid opens unpaid rather than failing.
use std::sync::Mutex;
use std::time::Duration;

use super::*;
use crate::plus::fast_tokens::{FastToken, TOKEN_SIZE};
use crate::private_dm_runtime::transport::call_path::watch::SILENT_AFTER;
use crate::private_dm_runtime::transport::call_path::MOSH_OPERATOR;
use crate::private_dm_runtime::transport::RendezvousAddress;

const ISSUER: [u8; 32] = [7; 32];

/// A device's tokens of `ISSUER`, as the call path draws them.
pub(super) struct Wallet(Mutex<Vec<FastToken>>);

impl Wallet {
    pub(super) fn holding(count: u8) -> Arc<Self> {
        Self::of(0..count)
    }

    fn of(serials: impl IntoIterator<Item = u8>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(serials.into_iter().map(token).collect())))
    }

    fn stock(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl FastTokens for Wallet {
    fn issuer(&self, count: usize) -> Option<[u8; 32]> {
        (self.stock() >= count).then_some(ISSUER)
    }

    fn take(&self, count: usize) -> Option<Vec<FastToken>> {
        let mut tokens = self.0.lock().unwrap();
        (tokens.len() >= count).then(|| tokens.drain(..count).collect())
    }

    fn restore(&self, tokens: &[FastToken]) {
        self.0.lock().unwrap().splice(..0, tokens.iter().cloned());
    }
}

/// The `serial`th token of `ISSUER`; tokens of one serial are one token.
fn token(serial: u8) -> FastToken {
    let mut bytes = vec![serial; TOKEN_SIZE];
    bytes[66..98].copy_from_slice(&ISSUER);
    FastToken::from_bytes(bytes).unwrap()
}

/// A net with plain relays of two operators and two fast relays of
/// `ISSUER`, and a call between sides paying from `alice` and `bob`.
fn paid_call(alice: Arc<Wallet>, bob: Arc<Wallet>) -> Call {
    Call::on(fast_net().0, (false, alice), (false, bob), true)
}

/// The net of [`paid_call`] and its two fast relays' ids.
fn fast_net() -> (Arc<MemoryNet>, [String; 2]) {
    let net = MemoryNet::private_addresses();
    net.add_onion_relay("op-a");
    net.add_onion_relay("op-b");
    let fast = [(); 2].map(|()| net.add_fast_relay(MOSH_OPERATOR, ISSUER));
    (net, fast)
}

/// Sends a packet each way and answers each side's route.
fn exchange(call: &Call) -> [CallRoute; 2] {
    call.settle();
    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::received(&call.bob), 1);
    assert_eq!(Call::received(&call.alice), 1);
    [Call::route(&call.alice), Call::route(&call.bob)]
}

#[test]
fn sides_that_pay_their_relays_send_full_video_and_unpaid_ones_stay_capped() {
    let (alice, bob) = (Wallet::holding(4), Wallet::holding(4));
    let paid = paid_call(alice.clone(), bob.clone());
    for route in exchange(&paid) {
        assert_eq!(route.kind, CallRouteKind::Onion);
        assert!(route.fast, "a route both relays took a token for");
        assert!(route
            .relays
            .iter()
            .all(|r| r.operator_class == RelayOperator::Mosh));
    }
    assert_eq!((alice.stock(), bob.stock()), (2, 2), "one token per relay");

    let unpaid = paid_call(Wallet::holding(0), Wallet::holding(0));
    for route in exchange(&unpaid) {
        assert_eq!(route.kind, CallRouteKind::Onion);
        assert!(!route.fast);
    }
}

#[test]
fn a_mosh_plus_side_gifts_its_peer_tokens_so_both_legs_carry_full_video() {
    // Alice calls first in one call and is called in the other: the Plus
    // side's leg is fast whichever side started.
    for plus_is_alice in [true, false] {
        let plus = Wallet::holding(6);
        let (alice, bob) = match plus_is_alice {
            true => (plus.clone(), Wallet::holding(0)),
            false => (Wallet::holding(0), plus.clone()),
        };
        let call = paid_call(alice, bob);
        for route in exchange(&call) {
            assert_eq!(route.kind, CallRouteKind::Onion);
            assert!(route.fast, "each leg went through relays it paid");
        }
        assert_eq!(plus.stock(), 2, "two for its own leg, two given away");
    }
}

#[test]
fn a_side_short_of_tokens_for_both_legs_gives_none_and_keeps_what_no_relay_saw() {
    let alice = Wallet::holding(3);
    let call = paid_call(alice.clone(), Wallet::holding(0));
    let [alice_route, bob_route] = exchange(&call);

    assert!(!alice_route.fast && !bob_route.fast);
    assert_eq!(alice.stock(), 3);
}

#[test]
fn a_peer_that_keeps_asking_gets_the_same_gift_once_per_call() {
    let alice = Wallet::holding(8);
    let call = paid_call(alice.clone(), Wallet::holding(0));
    let gifts = |told: Vec<PathSignal>| -> Vec<Vec<FastToken>> {
        told.into_iter()
            .filter_map(|signal| match signal {
                PathSignal::Gift(tokens) => Some(tokens),
                _ => None,
            })
            .collect()
    };
    let first = gifts(call.settle());
    assert_eq!(first.len(), 1);
    let [_, bob_route] = exchange(&call);

    let paths = Call::paths(&call.alice);
    for _ in 0..3 {
        paths.receive_call(&call.alice.peer, PathSignal::NeedTokens);
        assert_eq!(gifts(paths.step_call(&call.alice.peer)), first);
    }
    assert_eq!(alice.stock(), 4, "one gift and one paid leg");

    let gift = PathSignal::Gift(first[0].clone());
    Call::paths(&call.bob).receive_call(&call.bob.peer, gift);
    assert_eq!(
        exchange(&call)[1],
        bob_route,
        "a repeated gift changes nothing"
    );
}

#[test]
fn a_side_without_tokens_asks_at_most_three_times_per_peer_rendezvous() {
    let call = paid_call(Wallet::holding(0), Wallet::holding(0));
    let count = |told: &[PathSignal], ask: bool| {
        told.iter()
            .filter(|signal| match ask {
                true => matches!(signal, PathSignal::NeedTokens),
                false => matches!(signal, PathSignal::Onion(_)),
            })
            .count()
    };
    let mut asks = count(&call.settle(), true);
    assert_eq!(asks, 2, "each side asked its peer");

    for _ in 0..10 {
        call.wait(Duration::from_secs(6));
        let told = call.settle();
        assert_eq!(count(&told, false), 2, "each side repeats its rendezvous");
        asks += count(&told, true);
    }
    assert_eq!(asks, 6, "a peer that never answers is asked three times");

    let moved = RendezvousAddress::try_from("b2.0b.ff".to_string()).unwrap();
    let alice = Call::paths(&call.alice);
    alice.receive_call(&call.alice.peer, PathSignal::Onion(moved));
    let told = alice.step_call(&call.alice.peer);
    assert_eq!(count(&told, true), 1, "a new rendezvous is asked anew");
}

#[test]
fn a_lost_ask_or_gift_is_asked_again_and_both_legs_still_carry_full_video() {
    let lost_ask = |signal: &PathSignal| matches!(signal, PathSignal::NeedTokens);
    let lost_gift = |signal: &PathSignal| matches!(signal, PathSignal::Gift(_));
    for loses in [lost_ask, lost_gift] {
        let plus = Wallet::holding(8);
        let call = paid_call(plus.clone(), Wallet::holding(0));
        let mut lost = false;
        call.settle_losing(|signal| loses(signal) && !std::mem::replace(&mut lost, true));
        assert!(lost, "the net lost one");

        call.wait(Duration::from_secs(11));
        for route in exchange(&call) {
            assert!(route.fast, "the ask was repeated and answered");
        }
        assert_eq!(plus.stock(), 4, "one gift and one paid leg");
    }
}

#[test]
fn a_side_that_pays_its_own_leg_keeps_its_route_when_given_tokens() {
    let bob = Wallet::holding(4);
    let call = paid_call(Wallet::holding(4), bob.clone());
    let [_, before] = exchange(&call);

    let gift = PathSignal::Gift(vec![token(20), token(21)]);
    Call::paths(&call.bob).receive_call(&call.bob.peer, gift);

    assert_eq!(exchange(&call)[1], before);
    assert_eq!(bob.stock(), 2);
}

#[test]
fn a_refused_token_leaves_the_call_on_an_unpaid_route() {
    // Alice's second pair repeats her first, which both relays then hold.
    let alice = Wallet::of([0, 1, 0, 1]);
    let call = paid_call(alice.clone(), Wallet::of(10..14));
    assert!(exchange(&call)[0].fast);

    call.net.break_onion(true);
    assert!(Call::send(&call.alice).is_err(), "the route broke");
    call.net.break_onion(false);
    let [route, _] = exchange(&call);

    assert_eq!(route.kind, CallRouteKind::Onion);
    assert!(!route.fast, "the relay refused the replayed token");
    assert!(!route.ask_direct, "a refused token never fails a call");
    assert_eq!(alice.stock(), 0, "tokens a relay saw are spent");
}

// A relay over its bandwidth limit refuses the route before it takes its
// token: the side keeps that one, and the relay before it spent its own.
#[test]
fn a_relay_over_its_limit_leaves_its_token_with_the_caller() {
    let alice = Wallet::holding(4);
    let (net, [_, second]) = fast_net();
    net.fill_fast_relay(&second);
    let call = Call::on(
        net,
        (false, alice.clone()),
        (false, Wallet::holding(4)),
        true,
    );

    let [route, _] = exchange(&call);

    assert!(!route.fast, "the full relay refused the paid route");
    assert_eq!(alice.stock(), 3, "only the first relay's token is spent");
}

#[test]
fn a_maximum_anonymity_call_pays_no_relay_and_gives_no_tokens() {
    for bob in [Wallet::holding(4), Wallet::holding(0)] {
        let alice = Wallet::holding(4);
        let call = paid_call(alice.clone(), bob.clone());
        for side in [&call.alice, &call.bob] {
            side.settings.set_max_calls(true);
        }
        for route in exchange(&call) {
            assert!(!route.fast);
        }
        assert_eq!(alice.stock(), 4);
    }
}

// A side waiting at a fast relay that turns out deaf moves off it, though
// that relay redeems its tokens: Moss picks a retired relay last (MOSH-191).
#[test]
fn a_deaf_fast_rendezvous_moves_to_another_relay() {
    let (net, fast) = fast_net();
    let wallets = (Wallet::holding(20), Wallet::holding(20));
    let call = Call::on(net, (false, wallets.0), (false, wallets.1), true);
    exchange(&call);
    let deaf = call.net.rendezvous_relay(ALICE).unwrap();
    assert!(fast.contains(&deaf), "alice waits at a fast relay");
    call.net.deafen_onion_relay(&deaf, true);

    call.talk(SILENT_AFTER + Duration::from_secs(1));

    let [alice, bob] = call.talk(Duration::from_secs(2));
    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_ne!(call.net.rendezvous_relay(ALICE), Some(deaf));
}
