use super::*;
use crate::account_id::AccountId;
use crate::conversation::mesh::PeerDetail;

fn peer(id: &str, relayed: bool) -> PeerDetail {
    PeerDetail {
        id: id.to_string(),
        addr: "10.0.0.1:4001".to_string(),
        relayed,
    }
}

// The shared node connects to unrelated world peers, so a crowded mesh
// says nothing about one counterpart: only its own row does.
#[test]
fn reach_matches_the_counterpart_row_not_the_crowd() {
    let counterpart = "aa".repeat(32);
    let stranger = "bb".repeat(32);

    let crowd = MeshInfo {
        peer_count: 50,
        direct_peer_count: 40,
        peer_details: vec![peer(&stranger, false)],
        ..Default::default()
    };
    assert_eq!(reach_of(&counterpart, &crowd), PeerTransport::None);

    let relayed = MeshInfo {
        peer_details: vec![peer(&stranger, false), peer(&counterpart, true)],
        ..Default::default()
    };
    assert_eq!(reach_of(&counterpart, &relayed), PeerTransport::Relayed);

    let direct = MeshInfo {
        peer_details: vec![peer(&counterpart, false)],
        ..Default::default()
    };
    assert_eq!(reach_of(&counterpart, &direct), PeerTransport::Direct);
}

#[test]
fn memory_net_delivers_only_over_reachable_links_and_honors_drops() {
    use memory::MemoryNet;
    let net = MemoryNet::new();
    let a = net.endpoint("a");
    let b = net.endpoint("b");

    // No link yet: nobody to publish to.
    assert!(matches!(
        a.publish("room", "chan", b"x"),
        Err(PublishError::NoPeers(_))
    ));
    assert_eq!(a.reach(&"b".into()), PeerTransport::None);

    net.link("a", "b", PeerTransport::Relayed);
    assert_eq!(a.reach(&"b".into()), PeerTransport::Relayed);
    assert_eq!(
        b.reach(&"a".into()),
        PeerTransport::None,
        "links are one-way"
    );
    a.publish("room", "chan", b"one")
        .expect("linked publish is accepted");
    assert_eq!(b.drain().len(), 1);
    assert!(
        a.drain().is_empty(),
        "a frame never comes back to its sender"
    );

    net.drop_frames("a", "b", |_, payload| payload == b"lost");
    a.publish("room", "chan", b"lost")
        .expect("a dropped frame is still accepted");
    a.publish("room", "chan", b"kept").expect("publish");
    let kept = b.drain();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].payload, b"kept");

    a.connect_peer(&"b".into()).expect("connect is recorded");
    assert_eq!(net.connect_requests("a"), vec!["b".to_string()]);
}

#[test]
fn memory_call_packets_honor_drop_rules_without_reporting_send_failure() {
    let net = memory::MemoryNet::new();
    let a = net.endpoint("a");
    let b = net.endpoint("b");
    let channel = format!("{}a", crate::moss_ffi::PACKET_INBOX_CHANNEL_PREFIX);
    let dropped_channel = channel.clone();
    net.link("a", "b", PeerTransport::Relayed);
    net.drop_frames("a", "b", move |channel, payload| {
        channel == dropped_channel && payload == b"lost"
    });
    a.send_call_packet(&"b".into(), b"lost").unwrap();
    a.send_call_packet(&"b".into(), b"kept").unwrap();
    let packets = b.drain_call_packets();
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].channel, channel);
    assert_eq!(packets[0].payload, b"kept");
    assert!(b.drain_call_packets().is_empty());
    assert!(b.drain().is_empty());
    assert!(b.send_call_packet(&"a".into(), b"unreachable").is_err());
}

// Sessions name accounts and the mesh names nodes. The memory net, like Moss
// after MOSH-178, puts every account on a node id of its own, so a session
// that read a node id as a counterpart would find nobody (ADR 0057).
#[test]
fn an_account_is_reached_at_the_node_it_resolves_to() {
    let net = memory::MemoryNet::new();
    let a = net.endpoint("a");
    let bob = AccountId::from("b");
    net.link("a", "b", PeerTransport::Relayed);

    let report = a.mesh_info().expect("the memory net reports its mesh");
    let rows: Vec<&str> = report
        .peer_details
        .iter()
        .map(|peer| peer.id.as_str())
        .collect();
    assert_eq!(rows, [net.node_of("b").as_str()]);
    assert_ne!(
        net.node_of("b"),
        "b",
        "the mesh row names a node, not an account"
    );
    assert_eq!(a.reach_in(&bob, &report), PeerTransport::Relayed);
    assert_eq!(reach_of(bob.as_str(), &report), PeerTransport::None);
}

// The memory model must keep the contact route's sinks (an opener's stream
// reaches only the onion service, an answer only the stream listening on
// its channel), or scenarios that assert openers never see each other would
// pass by construction.
#[test]
fn contact_route_guests_reach_hosts_and_hosts_reach_only_subscribed_guests() {
    let net = memory::MemoryNet::new();
    let (host, first, second) = (
        net.endpoint("host"),
        net.endpoint("first"),
        net.endpoint("second"),
    );
    let channels = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    host.host("room", &[1; 32], &channels(&["req"])).unwrap();
    let onion = ed25519_dalek::SigningKey::from_bytes(&[1; 32])
        .verifying_key()
        .to_bytes();
    first
        .join("room", &[onion], &channels(&["req", "reply-1"]))
        .unwrap();
    second
        .join("room", &[onion], &channels(&["req", "reply-2"]))
        .unwrap();
    let elsewhere = net.endpoint("elsewhere");
    elsewhere
        .join("room", &[[9; 32]], &channels(&["req"]))
        .unwrap();
    assert!(
        matches!(
            elsewhere.publish("room", "req", b"to another onion"),
            Err(PublishError::NoPeers(_))
        ),
        "a guest reaches only the onions it dialled"
    );
    first.publish("room", "req", b"from first").unwrap();
    assert_eq!(host.drain().len(), 1);
    assert!(second.drain().is_empty());
    host.publish("room", "reply-1", b"to first").unwrap();
    assert_eq!(first.drain()[0].payload, b"to first");
    assert!(second.drain().is_empty());
    host.leave("room", &channels(&["req"]));
    assert!(matches!(
        first.publish("room", "req", b"again"),
        Err(PublishError::NoPeers(_))
    ));
    net.refuse_contact_routes("second");
    assert_eq!(
        second.host("other", &[3; 32], &[]),
        Err(crate::contact_address::ContactAddressError::Unavailable)
    );
}
