//! Maximum-mode calls: three relays of distinct operators, Mosh's own
//! counted per server (MOSH-179, MOSH-193), and how the header names them.
use super::*;

#[test]
fn maximum_mode_routes_through_three_operators() {
    let call = Call::new(false, false);
    call.alice.settings.set_max_calls(true);
    call.bob.settings.set_max_calls(true);
    call.settle();

    Call::send(&call.alice).unwrap();
    let route = Call::route(&call.alice);
    let mut operators: Vec<_> = route
        .relays
        .iter()
        .map(|r| r.operator_name.clone())
        .collect();
    operators.sort();
    assert_eq!(operators, ["op-a", "op-b", "op-c"]);
    assert_eq!(Call::received(&call.bob), 1);
}

// Mosh's own relays are told apart by the host they run on (MOSH-193),
// and the header still names each of them Mosh.
#[test]
fn maximum_mode_routes_through_mosh_relays_on_three_hosts() {
    let call = Call::with_relays(false, false, &["mosh/dedi", "mosh/ovh-waw", "mosh/ovh-fra"]);
    call.alice.settings.set_max_calls(true);
    call.bob.settings.set_max_calls(true);
    call.settle();

    Call::send(&call.alice).unwrap();
    let route = Call::route(&call.alice);
    assert_eq!(route.kind, CallRouteKind::Onion);
    assert_eq!(route.relays.len(), 3);
    assert!(
        route
            .relays
            .iter()
            .all(|r| r.operator_class == RelayOperator::Mosh),
        "{:?}",
        route.relays
    );
    assert_eq!(Call::received(&call.bob), 1);
}

#[test]
fn a_tag_that_only_starts_like_mosh_names_a_member() {
    let call = Call::with_relays(false, false, &["moshi", "mosh-fan"]);
    call.settle();

    Call::send(&call.alice).unwrap();
    let route = Call::route(&call.alice);
    assert_eq!(route.relays.len(), 2);
    assert!(route
        .relays
        .iter()
        .all(|r| r.operator_class == RelayOperator::Member));
}

#[test]
fn maximum_mode_without_a_third_operator_asks_instead() {
    let call = Call::with_relays(false, false, &["op-a", "op-b", "op-b"]);
    call.alice.settings.set_max_calls(true);
    call.settle_retries();

    let route = Call::route(&call.alice);
    assert_eq!(route.kind, CallRouteKind::Failed);
    assert!(route.ask_direct);
    assert!(Call::send(&call.alice).is_err());
    assert_eq!(call.direct_packets(), 0);
}
