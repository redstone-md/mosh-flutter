//! How often a silent call renews its rendezvous (MOSH-191): once per
//! silence, then it asks to go direct while it stays silent, and the native
//! call holds it until the user could answer. A path that carried the call
//! for a while renews anew, and only now and then does a renewal move this
//! node's guard.
use super::*;
use crate::native_call::recovery;

/// Every relay of the net drops what it carries from now on, or stops.
fn silence_all(call: &Call, silent: bool) {
    for relay in call.net.onion_relays() {
        call.net.silence_onion_relay(&relay, silent);
    }
}

/// Alice's relay hands her nothing until she hears nothing.
fn deafen_alice_for_a_while(call: &Call) {
    let relay = call.net.rendezvous_relay(ALICE).unwrap();
    call.net.deafen_onion_relay(&relay, true);
    call.talk(Duration::from_secs(9));
    call.net.deafen_onion_relay(&relay, false);
}

impl Call {
    /// A call in which bob, a contact that stays silent on purpose, sends
    /// nothing until alice asks to go direct. Answers the relay she waits
    /// at once her route opened and then.
    fn shunned(&self) -> [Option<String>; 2] {
        let started = self.now();
        let mut opened = None;
        while !Call::route(&self.alice).ask_direct {
            assert!(
                self.now() - started < Duration::from_secs(300),
                "never asked"
            );
            if Call::send(&self.alice).is_ok() {
                opened.get_or_insert_with(|| self.net.rendezvous_relay(ALICE));
            }
            self.tick(false, &mut |_| false);
        }
        [opened.flatten(), self.net.rendezvous_relay(ALICE)]
    }

    fn hang_up(&self) {
        for side in [&self.alice, &self.bob] {
            Call::paths(side).end_call(&side.peer);
        }
    }
}

#[test]
fn a_path_that_stays_silent_asks_and_renews_no_more() {
    let call = Call::talking(8);
    let opened = call.net.rendezvous_opened();
    silence_all(&call, true);

    call.talk(Duration::from_secs(60));

    assert!(Call::route(&call.alice).ask_direct);
    let renewed = call.net.rendezvous_opened();
    assert!(renewed > opened, "the path renewed first");
    call.talk(Duration::from_secs(300));
    assert_eq!(call.net.rendezvous_opened(), renewed, "and then no more");
    assert!(Call::route(&call.alice).ask_direct);
    assert_eq!(call.direct_packets(), 0);
}

#[test]
fn packets_that_come_back_keep_a_path_that_renewed_in_vain() {
    let call = Call::talking(8);
    silence_all(&call, true);
    call.talk(Duration::from_secs(60));
    assert!(Call::route(&call.alice).ask_direct);

    silence_all(&call, false);
    let [alice, bob] = call.talk(Duration::from_secs(10));

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    let route = Call::route(&call.alice);
    assert!(!route.ask_direct);
    assert_eq!(route.kind, CallRouteKind::Onion);
}

// A silence half a minute after the last one renews nothing; one after the
// path carried the call for a minute does.
#[test]
fn a_path_renews_again_once_it_carried_the_call_for_a_while() {
    let call = Call::talking(8);
    let opened = call.net.rendezvous_opened();

    deafen_alice_for_a_while(&call);
    call.talk(Duration::from_secs(30));
    deafen_alice_for_a_while(&call);
    let [alice, bob] = call.talk(Duration::from_secs(61));
    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_eq!(call.net.rendezvous_opened(), opened + 1);

    deafen_alice_for_a_while(&call);
    call.talk(Duration::from_secs(10));
    assert_eq!(call.net.rendezvous_opened(), opened + 2);
    assert!(!Call::route(&call.alice).ask_direct);
}

// The rendezvous relay sees this node's address. A contact silent call after
// call must not walk alice's guard onto a relay it runs: her first renewal
// retires the guard, the rest wait at it until half an hour has passed.
#[test]
fn a_contact_silent_call_after_call_moves_the_guard_once_in_half_an_hour() {
    let call = Call::talking(8);
    let [before, after] = call.shunned();
    assert_ne!(before, after, "the first renewal retires the guard");
    let retired_by = call.now();

    while call.now() - retired_by < Duration::from_secs(25 * 60) {
        call.hang_up();
        call.wait(Duration::from_secs(3 * 60));
        let [before, after] = call.shunned();
        assert_eq!(before, after, "renewed at the guard");
    }
    call.hang_up();
    call.wait(Duration::from_secs(6 * 60));
    let [before, after] = call.shunned();
    assert_ne!(before, after, "half an hour on, it retires again");
}

// The native call ends a call that stays disconnected unless its path is
// still being built (`native_call/recovery.rs`). Taking ICE as lost from
// the moment the call falls silent, the question comes while the call is
// held, and the user has the native window to answer it: when every relay
// drops what it carries, when the renewed rendezvous is refused too, and
// when only bob falls silent while alice's packets still leave.
#[test]
fn a_silent_call_is_held_until_the_user_had_time_to_answer() {
    for (relays_silent, refused, bob_sends) in [
        (true, false, true),
        (true, true, true),
        (false, false, false),
    ] {
        let call = Call::talking(8);
        silence_all(&call, relays_silent);
        call.net.break_onion(refused);
        let silent_since = call.now();
        let (mut held_since, mut lost, mut asked) = (None, None, None);

        while asked.is_none_or(|at| call.now() - at < recovery::WINDOW) {
            let waited = call.now() - silent_since;
            assert!(waited < Duration::from_secs(300), "never asked");
            let _ = Call::send(&call.alice);
            if bob_sends {
                let _ = Call::send(&call.bob);
            }
            call.tick(false, &mut |_| false);
            let route = Call::route(&call.alice);
            let held = recovery::held(&mut held_since, route.waits, call.now());
            let ended = recovery::expired(&mut lost, held, call.now());
            assert!(!ended, "the call ended {waited:?} in");
            if route.ask_direct && asked.is_none() {
                assert!(held, "asked {waited:?} in, after the hold");
                asked = Some(call.now());
            }
        }
    }
}
