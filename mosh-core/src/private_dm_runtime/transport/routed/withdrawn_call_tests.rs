//! A direct call one side takes back mid-call (MOSH-185): "always
//! anonymous" turned on withdraws its user's agreement, the other side is
//! told, and both carry media over the onion again. The node moves after
//! a direct call, and its onion calls open their rendezvous anew.
use super::*;
use crate::private_dm_runtime::transport::call_path::paths::ANNOUNCE_EVERY as REPEAT;

/// Strangers whose users both agreed to go direct, with Bob's media
/// already going straight to Alice's node.
fn direct_call(call: &Call) {
    for side in [&call.alice, &call.bob] {
        Call::paths(side).call_directly(&side.peer);
    }
    call.settle();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::route(&call.bob).kind, CallRouteKind::Direct);
    Call::received(&call.alice);
}

/// Turns "always anonymous" on for `side` the way the setting does, which
/// also moves its node and with it the rendezvous it waits at.
fn turn_always_anonymous_on(side: &Side) {
    side.settings.set_always_anonymous(true);
    side.transport.rotate_address();
}

/// Both sides send once: each packet arrives, none of it direct, and both
/// headers show the onion.
fn assert_both_on_the_onion(call: &Call, direct: usize) {
    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(
        call.direct_packets(),
        direct,
        "nothing goes direct any more"
    );
    assert_eq!(Call::received(&call.bob), 1);
    assert_eq!(Call::received(&call.alice), 1);
    for side in [&call.alice, &call.bob] {
        let route = Call::route(side);
        assert_eq!(route.kind, CallRouteKind::Onion);
        assert!(!route.ask_direct);
    }
}

#[test]
fn a_withdrawn_direct_call_moves_both_sides_to_the_onion() {
    let call = Call::strangers();
    call.settle();
    direct_call(&call);
    let direct = call.direct_packets();

    turn_always_anonymous_on(&call.alice);
    call.settle();

    assert_both_on_the_onion(&call, direct);
}

// A direct call usually follows an onion that failed: withdrawing it builds
// the onion anew on both sides rather than leaving them with no path.
#[test]
fn a_withdrawn_call_builds_the_onion_that_had_failed() {
    let call = Call::strangers();
    call.net.break_onion(true);
    call.settle_retries();
    direct_call(&call);
    let direct = call.direct_packets();
    call.net.break_onion(false);

    turn_always_anonymous_on(&call.alice);
    call.settle();

    assert_both_on_the_onion(&call, direct);
}

#[test]
fn a_lost_withdrawal_is_told_again() {
    let call = Call::strangers();
    call.settle();
    direct_call(&call);

    turn_always_anonymous_on(&call.alice);
    call.settle_losing(|signal| matches!(signal, PathSignal::Withdraw));
    assert!(
        Call::send(&call.bob).is_err(),
        "bob has not heard and still sends to the node alice left"
    );
    let direct = call.direct_packets();
    call.wait(REPEAT);
    call.settle();

    assert_both_on_the_onion(&call, direct);
}

#[test]
fn a_peer_that_withdrew_is_told_no_node_until_it_agrees_again() {
    let call = Call::strangers();
    call.settle();
    direct_call(&call);

    turn_always_anonymous_on(&call.alice);
    call.settle();
    call.wait(REPEAT);
    let told = call.settle();
    assert!(!told
        .iter()
        .any(|signal| matches!(signal, PathSignal::Direct(_))));

    call.alice.settings.set_always_anonymous(false);
    Call::paths(&call.alice).call_directly(&call.alice.peer);
    call.settle();
    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::route(&call.alice).kind, CallRouteKind::Direct);
    assert_eq!(Call::route(&call.bob).kind, CallRouteKind::Direct);
}

// Alice's direct call with Carol ends while she is on an onion call with
// Bob. Her node moves and takes its rendezvous with it, so the call with
// Bob waits at a new one.
#[test]
fn a_node_moved_after_a_direct_call_keeps_other_calls_on_the_onion() {
    let call = Call::strangers();
    call.settle();
    let carol = AccountId::new("carol");
    let alice = Call::paths(&call.alice);
    alice.step_call(&carol);
    alice.call_directly(&carol);

    alice.end_call(&carol);
    call.settle();

    assert_both_on_the_onion(&call, 0);
}
