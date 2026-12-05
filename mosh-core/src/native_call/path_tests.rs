//! The owner's side of a call path, on two routed endpoints of the test net
//! that do not trust each other.
use super::*;
use crate::native_call::types::Context;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::transport::{
    AnonymitySettings, CallPackets, Counterpart, PeerTransport, RoutedDmTransport,
};
use std::sync::Arc;

fn endpoint(net: &Arc<MemoryNet>, me: &str, peer: &str) -> Arc<RoutedDmTransport> {
    let transport = RoutedDmTransport::new(
        net.endpoint(me),
        MemoryNet::onion_net().endpoint(me),
        AnonymitySettings::new(false),
    );
    transport.note_counterpart(
        "room",
        &Counterpart {
            accounts: vec![AccountId::new(peer)],
            onion: None,
            trusted: false,
            ..Default::default()
        },
    );
    transport
}

fn calling(peer: &str, caller: bool) -> State {
    State {
        context: Some(Context {
            session_id: "dm".into(),
            call_id: "call".into(),
            superseded: None,
            active: true,
            caller,
            caller_signer: "a".into(),
            callee_signer: Some("b".into()),
            peer: Some(AccountId::new(peer)),
        }),
        ..State::default()
    }
}

/// Hands every path signal `from` emitted to `to`, as the call controls do.
fn deliver(from: &mut State, to: &mut State) {
    for (_, _, signal) in from.outbound.drain(..) {
        to.receive(signal);
    }
}

#[test]
fn path_signals_cross_the_call_and_the_route_follows_the_packets() {
    let net = MemoryNet::private_addresses();
    net.link_both("alice", "bob", PeerTransport::Direct);
    for operator in ["op-a", "op-b"] {
        net.add_onion_relay(operator);
    }
    let (alice, bob) = (
        endpoint(&net, "alice", "bob"),
        endpoint(&net, "bob", "alice"),
    );
    let (mut a, mut b) = (calling("bob", true), calling("alice", false));
    let camera = Signal::Camera {
        nonce: vec![7; 16],
        enabled: true,
    };
    a.receive(camera.clone());
    let (mut path_a, mut path_b) = (CallPath::default(), CallPath::default());

    for _ in 0..6 {
        path_a.step(&mut a, &*alice);
        deliver(&mut a, &mut b);
        path_b.step(&mut b, &*bob);
        deliver(&mut b, &mut a);
    }

    assert_eq!(Vec::from(a.inbound.clone()), [camera], "other signals stay");
    assert_eq!(a.snapshot.route.kind, CallRouteKind::Connecting);
    alice
        .send_call_packet(&AccountId::new("bob"), b"MCN1")
        .unwrap();
    path_a.step(&mut a, &*alice);
    assert_eq!(a.snapshot.route.kind, CallRouteKind::Onion);
    assert_eq!(a.snapshot.route.relays.len(), 2);

    a.context = None;
    path_a.step(&mut a, &*alice);
    let paths = alice.call_paths().unwrap();
    assert_eq!(
        paths.call_route(&AccountId::new("bob")),
        CallRoute::default()
    );
    assert!(alice
        .send_call_packet(&AccountId::new("bob"), b"MCN1")
        .is_err());
}
