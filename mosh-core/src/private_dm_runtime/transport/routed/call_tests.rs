//! Call packets between two installations on the test net, where Moss's
//! direct path and its onion share one net (MOSH-179).
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::account_id::AccountId;
use crate::private_dm_runtime::transport::call_path::tries::{GIVE_UP_AFTER, RETRY_EVERY};
use crate::private_dm_runtime::transport::call_path::RelayOperator;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::transport::{
    call_packet_channel, AnonymitySettings, CallPackets, CallPathControl, CallRoute, CallRouteKind,
    Counterpart, DmTransport, FastTokens, NodeAddressing, PathSignal, PeerTransport,
    RoutedDmTransport,
};
use fast_call_tests::Wallet;

#[path = "fast_call_tests.rs"]
mod fast_call_tests;
#[path = "retry_call_tests.rs"]
mod retry_call_tests;
#[path = "withdrawn_call_tests.rs"]
mod withdrawn_call_tests;

const ALICE: &str = "alice";
const BOB: &str = "bob";
const PACKET: &[u8] = b"MCN1 a call packet";

struct Side {
    transport: Arc<RoutedDmTransport>,
    settings: Arc<AnonymitySettings>,
    peer: AccountId,
}

struct Call {
    net: Arc<MemoryNet>,
    alice: Side,
    bob: Side,
    /// Both sides' time, which moves only when a test moves it.
    now: Arc<Mutex<Instant>>,
}

impl Call {
    /// Two installations whose direct path works both ways, each with the
    /// other's node in its book, on a net with relays of three operators.
    /// Each trusts the other or not.
    fn new(alice_trusts: bool, bob_trusts: bool) -> Self {
        Self::with_relays(alice_trusts, bob_trusts, &["op-a", "op-b", "op-c"])
    }

    /// Two untrusting installations that never learned each other's node.
    fn strangers() -> Self {
        Self::build(false, false, &["op-a", "op-b", "op-c"], false)
    }

    fn with_relays(alice_trusts: bool, bob_trusts: bool, operators: &[&str]) -> Self {
        Self::build(alice_trusts, bob_trusts, operators, true)
    }

    fn build(alice_trusts: bool, bob_trusts: bool, operators: &[&str], known: bool) -> Self {
        let net = MemoryNet::private_addresses();
        for operator in operators {
            net.add_onion_relay(operator);
        }
        let none = || Wallet::holding(0);
        Self::on(net, (alice_trusts, none()), (bob_trusts, none()), known)
    }

    /// Two installations on `net`, each trusting the other or not and
    /// paying fast relays from its wallet.
    fn on(
        net: Arc<MemoryNet>,
        alice: (bool, Arc<dyn FastTokens>),
        bob: (bool, Arc<dyn FastTokens>),
        known: bool,
    ) -> Self {
        net.link_both(ALICE, BOB, PeerTransport::Direct);
        let tor = MemoryNet::onion_net();
        let now = Arc::new(Mutex::new(Instant::now()));
        let side = |me: &str, peer: &str, (trusts, tokens): (bool, Arc<dyn FastTokens>)| {
            let settings = AnonymitySettings::new(false);
            let direct = net.endpoint(me);
            let time = Arc::clone(&now);
            let transport = RoutedDmTransport::with_tokens(
                direct.clone(),
                tor.endpoint(me),
                settings.clone(),
                Arc::new(move || *time.lock().unwrap()),
                tokens,
            );
            let peer = AccountId::new(peer);
            transport.note_counterpart(
                &format!("room-{me}"),
                &Counterpart {
                    accounts: vec![peer.clone()],
                    onion: None,
                    trusted: trusts,
                    ..Default::default()
                },
            );
            if known {
                let node = net.endpoint(peer.as_str()).local_address().unwrap();
                direct.learn_address(&peer, node);
            }
            Side {
                transport,
                settings,
                peer,
            }
        };
        let alice = side(ALICE, BOB, alice);
        let bob = side(BOB, ALICE, bob);
        Self {
            net,
            alice,
            bob,
            now,
        }
    }

    fn wait(&self, time: Duration) {
        *self.now.lock().unwrap() += time;
    }

    fn paths(side: &Side) -> &dyn CallPathControl {
        side.transport
            .call_paths()
            .expect("routed calls decide paths")
    }

    /// Lets both sides tell each other what their paths need until
    /// nothing changes; the transport's jobs run in place in tests.
    /// Answers everything the two sides told each other.
    fn settle(&self) -> Vec<PathSignal> {
        self.settle_losing(|_| false)
    }

    /// [`Self::settle`] on a net that loses what `lost` picks.
    fn settle_losing(&self, mut lost: impl FnMut(&PathSignal) -> bool) -> Vec<PathSignal> {
        let mut told = Vec::new();
        let turns = [(&self.alice, &self.bob), (&self.bob, &self.alice)];
        for (from, to) in (0..6).flat_map(|_| turns) {
            for signal in Self::paths(from).step_call(&from.peer) {
                told.push(signal.clone());
                if !lost(&signal) {
                    Self::paths(to).receive_call(&to.peer, signal);
                }
            }
        }
        told
    }

    /// [`Self::settle`] for as long as a path that never opens takes to
    /// count as failed; each side opens it again meanwhile.
    fn settle_retries(&self) {
        let mut waited = Duration::ZERO;
        while waited <= GIVE_UP_AFTER {
            self.settle();
            self.wait(RETRY_EVERY);
            waited += RETRY_EVERY;
        }
        self.settle();
    }

    fn route(side: &Side) -> CallRoute {
        Self::paths(side).call_route(&side.peer)
    }

    fn send(side: &Side) -> Result<(), String> {
        side.transport.send_call_packet(&side.peer, PACKET)
    }

    /// The packets `side` received from its peer.
    fn received(side: &Side) -> usize {
        let channel = call_packet_channel(&side.peer);
        side.transport
            .drain_call_packets()
            .into_iter()
            .filter(|packet| packet.channel == channel && packet.payload == PACKET)
            .count()
    }

    fn direct_packets(&self) -> usize {
        self.net.direct_call_packets(ALICE) + self.net.direct_call_packets(BOB)
    }
}

#[test]
fn a_call_one_side_keeps_anonymous_never_goes_direct() {
    let call = Call::new(false, true);
    assert!(
        Call::send(&call.alice).is_err(),
        "nothing carries media before the onion route is open"
    );

    call.settle();

    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::received(&call.bob), 1);
    assert_eq!(Call::received(&call.alice), 1);
    assert_eq!(call.direct_packets(), 0, "both nodes know a direct path");
    assert_eq!(call.net.onion_packets(ALICE), 1);
    assert_eq!(call.net.onion_packets(BOB), 1);
}

#[test]
fn nothing_one_side_is_told_names_the_other_node() {
    let call = Call::new(false, false);
    let told = call.settle();

    assert!(!told.is_empty());
    assert!(!told
        .iter()
        .any(|signal| matches!(signal, PathSignal::Direct(_))));
    let wire = serde_json::to_string(&told).unwrap();
    for node in [call.net.node_of(ALICE), call.net.node_of(BOB)] {
        assert!(!wire.contains(&node), "{node} was told in {wire}");
    }
}

#[test]
fn a_failed_onion_asks_and_goes_direct_only_once_both_agree() {
    let call = Call::strangers();
    call.net.break_onion(true);
    call.settle_retries();

    for side in [&call.alice, &call.bob] {
        let route = Call::route(side);
        assert_eq!(route.kind, CallRouteKind::Failed);
        assert!(route.ask_direct);
        assert!(route.waits);
        assert!(Call::send(side).is_err());
    }
    assert_eq!(call.direct_packets(), 0);

    Call::paths(&call.alice).call_directly(&call.alice.peer);
    let told = call.settle();
    assert!(told
        .iter()
        .any(|signal| matches!(signal, PathSignal::Direct(_))));
    assert!(Call::send(&call.alice).is_err(), "bob has not agreed yet");
    assert!(
        Call::route(&call.alice).waits,
        "alice's call holds while bob decides"
    );
    assert_eq!(
        call.net.learned_node(BOB, ALICE),
        None,
        "bob learns alice's node only once he agrees"
    );
    assert!(Call::send(&call.bob).is_err());
    assert!(Call::route(&call.bob).ask_direct);
    assert_eq!(call.direct_packets(), 0);

    Call::paths(&call.bob).call_directly(&call.bob.peer);
    call.settle();
    Call::send(&call.alice).unwrap();
    Call::send(&call.bob).unwrap();
    assert_eq!(Call::received(&call.bob), 1);
    assert_eq!(Call::route(&call.alice).kind, CallRouteKind::Direct);
    assert!(!Call::route(&call.alice).ask_direct);
    assert!(!Call::route(&call.alice).waits);
}

#[test]
fn always_anonymous_never_asks_to_go_direct() {
    let call = Call::new(false, false);
    call.alice.settings.set_always_anonymous(true);
    call.net.break_onion(true);
    call.settle_retries();

    let route = Call::route(&call.alice);
    assert_eq!(route.kind, CallRouteKind::Failed);
    assert!(!route.ask_direct);
    assert!(!route.waits, "nothing is left to wait for");
    Call::paths(&call.alice).call_directly(&call.alice.peer);
    Call::paths(&call.bob).call_directly(&call.bob.peer);
    call.settle();
    assert!(Call::send(&call.alice).is_err());
    assert_eq!(call.net.direct_call_packets(ALICE), 0);
}

// Both users agreed to go direct, then one turned "always anonymous" on:
// from then on that side's media leaves the direct path.
#[test]
fn always_anonymous_turned_on_mid_call_takes_the_call_off_the_direct_path() {
    let call = Call::strangers();
    call.settle();
    for side in [&call.alice, &call.bob] {
        Call::paths(side).call_directly(&side.peer);
    }
    call.settle();
    Call::send(&call.alice).unwrap();
    let direct = call.net.direct_call_packets(ALICE);
    assert_eq!(direct, 1);

    call.alice.settings.set_always_anonymous(true);
    call.settle();
    let _ = Call::send(&call.alice);

    assert_eq!(call.net.direct_call_packets(ALICE), direct);
}

#[test]
fn the_indicator_shows_what_carried_the_last_packet() {
    let anonymous = Call::new(false, false);
    anonymous.settle();
    assert_eq!(
        Call::route(&anonymous.alice).kind,
        CallRouteKind::Connecting,
        "an open route that carried nothing yet"
    );
    Call::send(&anonymous.alice).unwrap();
    let route = Call::route(&anonymous.alice);
    assert_eq!(route.kind, CallRouteKind::Onion);
    let operators: Vec<_> = route
        .relays
        .iter()
        .map(|r| r.operator_name.as_str())
        .collect();
    assert_eq!(operators.len(), 2);
    assert_ne!(operators[0], operators[1]);
    assert!(
        (route.relays.iter()).all(|r| r.operator_class == RelayOperator::Member),
        "a name a relay chose for itself is a member's"
    );

    let trusted = Call::new(true, true);
    trusted.settle();
    Call::send(&trusted.alice).unwrap();
    assert_eq!(Call::route(&trusted.alice).kind, CallRouteKind::Direct);
    trusted.net.link(ALICE, BOB, PeerTransport::Relayed);
    Call::send(&trusted.alice).unwrap();
    assert_eq!(Call::route(&trusted.alice).kind, CallRouteKind::Relayed);
}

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
