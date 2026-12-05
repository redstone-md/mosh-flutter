//! Calls whose routes Mosh+ tokens pay for (MOSH-180): a side that pays
//! every relay of its route sends full video, any other keeps the onion's
//! cap, and a route that cannot be paid opens unpaid rather than failing.
use std::sync::Mutex;

use super::*;
use crate::plus::fast_tokens::{FastToken, TOKEN_SIZE};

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
    let net = MemoryNet::private_addresses();
    net.add_onion_relay("op-a");
    net.add_onion_relay("op-b");
    net.add_fast_relay("mosh", ISSUER);
    net.add_fast_relay("mosh", ISSUER);
    Call::on(net, (false, alice), (false, bob), true)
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
        assert!(route.relays.iter().all(|r| r.operator_name == "mosh"));
    }
    assert_eq!((alice.stock(), bob.stock()), (2, 2), "one token per relay");

    let unpaid = paid_call(Wallet::holding(0), Wallet::holding(0));
    for route in exchange(&unpaid) {
        assert_eq!(route.kind, CallRouteKind::Onion);
        assert!(!route.fast);
    }
}

#[test]
fn tokens_no_relay_saw_go_back_when_the_other_side_waits_at_a_plain_relay() {
    let alice = Wallet::holding(4);
    let call = paid_call(alice.clone(), Wallet::holding(0));
    let [alice_route, bob_route] = exchange(&call);

    assert!(!alice_route.fast && !bob_route.fast);
    assert_eq!(alice.stock(), 4);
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

#[test]
fn a_maximum_anonymity_call_pays_no_relay() {
    let (alice, bob) = (Wallet::holding(4), Wallet::holding(4));
    let call = paid_call(alice.clone(), bob.clone());
    for side in [&call.alice, &call.bob] {
        side.settings.set_max_calls(true);
    }
    for route in exchange(&call) {
        assert!(!route.fast);
    }
    assert_eq!((alice.stock(), bob.stock()), (4, 4));
}
