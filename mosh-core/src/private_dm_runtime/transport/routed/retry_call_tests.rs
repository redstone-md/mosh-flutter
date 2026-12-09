//! An anonymous call placed before the node knows any onion relay, as on a
//! node that just started or woke up (MOSH-192): the call keeps opening its
//! path while it lasts, and counts it failed only after a real window.
use super::*;
use crate::private_dm_runtime::transport::call_path::tries::RETRY_EVERY;

#[test]
fn a_call_placed_before_any_relay_is_known_opens_once_one_is() {
    let call = Call::strangers();
    call.net.break_onion(true);
    call.settle();

    call.net.break_onion(false);
    call.wait(RETRY_EVERY);
    call.settle();

    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::received(&call.bob), 1);
    assert_eq!(Call::received(&call.alice), 1);
    assert_eq!(call.direct_packets(), 0);
}

#[test]
fn a_cold_onion_asks_to_go_direct_only_after_the_retries_ran_out() {
    let call = Call::strangers();
    call.net.break_onion(true);
    call.settle();

    let route = Call::route(&call.alice);
    assert_eq!(route.kind, CallRouteKind::Connecting);
    assert!(!route.ask_direct, "one refusal is no failed path yet");
    assert!(route.waits);

    call.settle_retries();
    let route = Call::route(&call.alice);
    assert_eq!(route.kind, CallRouteKind::Failed);
    assert!(route.ask_direct);
}
