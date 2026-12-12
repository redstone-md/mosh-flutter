//! The call onion over a Moss that answers from a script: the rendezvous
//! and route it keeps per counterpart, what it closes, whose packets a
//! mailbox carries, and when a paid route's tokens count as spent.
use std::sync::{Arc, MutexGuard};

use super::*;
use crate::account_key::{replace_test_keystore, RestoreKeystore};
use crate::moss_ffi::{onion_asked, MossFfiRuntime, OnionScript, MOSS_TEST_LOCK};
use crate::plus::fast_tokens::{FastToken, TOKEN_SIZE};
use crate::private_group_runtime::test_store::open_test_store;
use crate::test_temp_directory::TempDirectory;

const LOCAL: &str = "a1.01.ff";
const NEXT_LOCAL: &str = "a2.01.ff";
const REMOTE: &str = "b1.02.ff";
const NEXT_REMOTE: &str = "b2.03.ff";
/// Moss found no route through relays that redeem the tokens.
const NO_ROUTE: i32 = -16;
/// A hop of the route failed; Moss_LastError names it and why.
const HOP_FAILED: i32 = -17;

/// A call onion on a running node whose onion answers from a script.
struct Onion {
    onion: Arc<MossCallOnion>,
    shared: Arc<SharedMossNode>,
    peer: AccountId,
    _identity: RestoreKeystore,
    _directory: TempDirectory,
    _lock: MutexGuard<'static, ()>,
}

impl Onion {
    fn scripted(script: OnionScript) -> Self {
        let lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let directory = TempDirectory::new("moss-call-onion");
        let store = Arc::new(open_test_store(&directory.path().join("store")));
        let identity = replace_test_keystore(Some(store));
        let mut moss = MossFfiRuntime::load_default().unwrap();
        moss.script_onion(script);
        let shared = SharedMossNode::new(Arc::new(moss));
        shared.acquire(0, None).unwrap();
        onion_asked();
        Self {
            onion: MossCallOnion::new(Arc::clone(&shared)),
            shared,
            peer: AccountId::new("bob"),
            _identity: identity,
            _directory: directory,
            _lock: lock,
        }
    }

    fn rendezvous(&self, fast_issuer: Option<[u8; 32]>) -> Result<RendezvousAddress, String> {
        self.onion
            .open_rendezvous(&self.peer, None, false, fast_issuer)
    }

    fn route(&self, remote: &str, max: bool) {
        self.onion
            .open_route(&self.peer, &address(remote), max)
            .unwrap();
    }

    fn paid_route(&self, remote: &str) -> Result<(), FastRouteError> {
        let tokens = [token(1), token(2)];
        self.onion
            .open_fast_route(&self.peer, &address(remote), &tokens)
    }
}

impl Drop for Onion {
    fn drop(&mut self) {
        self.shared.release();
    }
}

fn address(text: &str) -> RendezvousAddress {
    RendezvousAddress::try_from(text.to_string()).unwrap()
}

fn token(serial: u8) -> FastToken {
    FastToken::from_bytes(vec![serial; TOKEN_SIZE]).unwrap()
}

#[test]
fn a_new_rendezvous_closes_the_one_it_replaces() {
    let call = Onion::scripted(OnionScript::new(&[LOCAL, NEXT_LOCAL]));

    assert_eq!(call.rendezvous(None).unwrap(), address(LOCAL));
    assert_eq!(call.rendezvous(None).unwrap(), address(NEXT_LOCAL));

    assert_eq!(
        onion_asked(),
        ["rendezvous", "rendezvous", "close rendezvous a1.01.ff"]
    );
}

#[test]
fn a_holder_of_tokens_waits_at_a_fast_relay_and_else_at_any() {
    let call = Onion::scripted(OnionScript::new(&[LOCAL]));
    assert_eq!(call.rendezvous(Some([7; 32])).unwrap(), address(LOCAL));
    assert_eq!(onion_asked(), ["fast rendezvous", "rendezvous"]);
    drop(call);

    let mut script = OnionScript::new(&[LOCAL]);
    script.fast_relay = true;
    let call = Onion::scripted(script);
    assert_eq!(call.rendezvous(Some([7; 32])).unwrap(), address(LOCAL));
    assert_eq!(onion_asked(), ["fast rendezvous"]);
}

#[test]
fn packets_from_the_newest_route_s_mailbox_are_the_counterpart_s() {
    let call = Onion::scripted(OnionScript::new(&[LOCAL]));
    call.rendezvous(None).unwrap();
    call.route(REMOTE, false);
    assert_eq!(call.onion.account_of("b1"), Some(call.peer.clone()));

    call.route(NEXT_REMOTE, true);

    assert_eq!(call.onion.account_of("b1"), None);
    assert_eq!(call.onion.account_of("b2"), Some(call.peer.clone()));
    call.onion.send(&call.peer, b"packet").unwrap();
    assert_eq!(
        onion_asked()[1..],
        [
            "route to b1.02.ff over 2",
            "route to b2.03.ff over 3",
            "close route b1",
            "send on b2",
        ]
    );
}

#[test]
fn ending_a_call_closes_its_route_and_rendezvous() {
    let call = Onion::scripted(OnionScript::new(&[LOCAL]));
    call.rendezvous(None).unwrap();
    call.route(REMOTE, false);
    onion_asked();

    call.onion.close(&call.peer);

    assert_eq!(
        onion_asked(),
        ["close route b1", "close rendezvous a1.01.ff"]
    );
    assert_eq!(call.onion.account_of("b1"), None);
    assert!(call.onion.send(&call.peer, b"packet").is_err());
}

// A rendezvous nothing arrived at is retired, so Moss picks its relay last
// for a while. The route stays, and the counterpart's packets still count,
// until one opens anew.
#[test]
fn a_silent_call_retires_its_rendezvous_and_keeps_its_route() {
    let call = Onion::scripted(OnionScript::new(&[LOCAL, NEXT_LOCAL]));
    call.rendezvous(None).unwrap();
    call.route(REMOTE, false);
    onion_asked();

    call.onion.retire_rendezvous(&call.peer);
    call.rendezvous(None).unwrap();

    assert_eq!(onion_asked(), ["retire rendezvous a1.01.ff", "rendezvous"]);
    assert_eq!(call.onion.account_of("b1"), Some(call.peer.clone()));
}

// Moss will not put two relays of one subnet at the ends of a route, and
// says so; the path moves a rendezvous for that alone (MOSH-191).
#[test]
fn a_route_refused_for_ends_of_one_subnet_says_so() {
    for (refusal, shared_subnet) in [
        (
            "onion: no route: 0a1b2c and 3d4e5f share subnet 203.0.113.0/24",
            true,
        ),
        (
            "onion: no route: no 2 relays from distinct subnets found",
            false,
        ),
    ] {
        let mut script = OnionScript::new(&[LOCAL]);
        (script.route, script.refusal) = (NO_ROUTE, Some(refusal.into()));
        let call = Onion::scripted(script);
        call.rendezvous(None).unwrap();

        let refused = call.onion.open_route(&call.peer, &address(REMOTE), false);

        let refused = refused.unwrap_err();
        assert_eq!(refused.shared_subnet, shared_subnet, "{refusal}");
        assert!(refused.reason.contains(refusal), "{}", refused.reason);
        assert_eq!(call.onion.account_of("b1"), None);
    }
}

#[test]
fn a_rendezvous_moss_would_not_open_says_why() {
    let why = "onion route unavailable: no consenting relay to wait at";
    let mut script = OnionScript::new(&[]);
    script.refusal = Some(why.into());
    let call = Onion::scripted(script);

    let refused = call.rendezvous(None).unwrap_err();

    assert!(refused.contains(why), "{refused}");
}

#[test]
fn a_call_without_a_rendezvous_opens_no_route_and_spends_no_token() {
    let call = Onion::scripted(OnionScript::new(&[]));

    assert!(call
        .onion
        .open_route(&call.peer, &address(REMOTE), false)
        .is_err());
    assert!(matches!(
        call.paid_route(REMOTE),
        Err(FastRouteError::Unpaid)
    ));
    assert!(onion_asked().is_empty());
}

#[test]
fn tokens_count_as_spent_only_once_a_relay_could_see_them() {
    for (paid, spent) in [(NO_ROUTE, false), (-1, true)] {
        let mut script = OnionScript::new(&[LOCAL]);
        script.paid = paid;
        let call = Onion::scripted(script);
        call.rendezvous(None).unwrap();

        let failed = call.paid_route(REMOTE).unwrap_err();

        assert_eq!(matches!(failed, FastRouteError::Spent { .. }), spent);
        assert_eq!(call.onion.account_of("b1"), None, "no route opened");
    }
    let call = Onion::scripted(OnionScript::new(&[LOCAL]));
    call.rendezvous(None).unwrap();
    call.paid_route(REMOTE).unwrap();
    assert_eq!(call.onion.account_of("b1"), Some(call.peer.clone()));
    assert_eq!(onion_asked()[1..], ["paid route to b1.02.ff over 2"]);
}

// Moss names the hop that broke the route. A relay over its bandwidth
// limit refuses before it takes its token; the relays before it took
// theirs, and any other refusal counts every token as spent.
#[test]
fn a_relay_over_its_limit_leaves_its_own_token_unspent() {
    for (refusal, kept) in [
        ("onion relay 2 of 2 over its bandwidth limit", Some(1)),
        ("onion relay 1 of 2 over its bandwidth limit", Some(0)),
        ("onion relay 2 of 2 refused the token", None),
        ("onion target unreachable", None),
    ] {
        let mut script = OnionScript::new(&[LOCAL]);
        script.paid = HOP_FAILED;
        script.refusal = Some(refusal.into());
        let call = Onion::scripted(script);
        call.rendezvous(None).unwrap();

        let failed = call.paid_route(REMOTE).unwrap_err();

        assert!(
            matches!(failed, FastRouteError::Spent { kept: k, .. } if k == kept),
            "{refusal}: {failed:?}"
        );
    }
}
