use super::*;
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
    assert_eq!(a.reach("b"), PeerTransport::None);

    net.link("a", "b", PeerTransport::Relayed);
    assert_eq!(a.reach("b"), PeerTransport::Relayed);
    assert_eq!(b.reach("a"), PeerTransport::None, "links are one-way");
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

    a.connect_peer("b").expect("connect is recorded");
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
    a.send_call_packet("b", b"lost").unwrap();
    a.send_call_packet("b", b"kept").unwrap();
    let packets = b.drain_call_packets();
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].channel, channel);
    assert_eq!(packets[0].payload, b"kept");
    assert!(b.drain_call_packets().is_empty());
    assert!(b.drain().is_empty());
    assert!(b.send_call_packet("a", b"unreachable").is_err());
}

// The memory model must keep Moss's anonymous-room sinks, or scenarios that
// assert openers never see each other would pass by construction.
#[test]
fn anonymous_room_hosts_pass_a_guests_frame_only_to_guests_subscribed_to_its_channel() {
    let net = memory::MemoryNet::new();
    let (host, first, second, third) = (
        net.endpoint("host"),
        net.endpoint("first"),
        net.endpoint("second"),
        net.endpoint("third"),
    );
    let channels = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    host.host("room", &[1; 32], &channels(&["req"])).unwrap();
    first
        .join("room", &[2; 32], &channels(&["req", "reply-1"]))
        .unwrap();
    second
        .join("room", &[2; 32], &channels(&["req", "reply-2"]))
        .unwrap();
    third
        .join("room", &[2; 32], &channels(&["reply-3"]))
        .unwrap();
    first.publish("room", "req", b"from first").unwrap();
    assert_eq!(host.drain().len(), 1);
    assert_eq!(
        second.drain()[0].payload,
        b"from first",
        "the host gossips it on to a guest subscribed to the channel"
    );
    assert!(third.drain().is_empty());
    host.publish("room", "reply-1", b"to first").unwrap();
    assert_eq!(first.drain()[0].payload, b"to first");
    assert!(second.drain().is_empty());
    host.leave("room", &channels(&["req"]));
    assert!(matches!(
        first.publish("room", "req", b"again"),
        Err(PublishError::NoPeers(_))
    ));
    net.refuse_anonymous_rooms("second");
    assert_eq!(
        second.host("other", &[3; 32], &[]),
        Err(crate::contact_address::ContactAddressError::Unavailable)
    );
}
