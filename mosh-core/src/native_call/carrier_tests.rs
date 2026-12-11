//! How fast a call's packets may leave over the onion (MOSH-179/180): an
//! unpaid route keeps video to a few packets a second, a route paid with
//! Mosh+ tokens paces video as a direct call does.
use super::*;
use crate::native_call::packets::ONION_PACKET_BYTES;

fn onion(fast: bool) -> CallRoute {
    CallRoute {
        kind: CallRouteKind::Onion,
        fast,
        ..CallRoute::default()
    }
}

#[test]
fn an_unpaid_onion_route_keeps_video_at_the_onion_cap() {
    let unpaid = capacity(carrier(&onion(false), PeerTransport::None));
    assert_eq!(unpaid.video_bytes_per_second, 30_000);
    assert_eq!(unpaid.encoder_bits_per_second, 96_000);
}

#[test]
fn a_paid_onion_route_paces_video_as_a_direct_call_within_a_relay_pass() {
    let paid = capacity(carrier(&onion(true), PeerTransport::None));
    let direct = capacity(Carrier::Direct);
    assert_eq!(paid.encoder_bits_per_second, direct.encoder_bits_per_second);
    // The encoder's bitrate fits the video budget in Sphinx packets that
    // carry 1200 bytes of media each, and the whole pace fits the 1 MiB/s
    // a fast relay keeps for one route.
    let packets = (paid.video_bytes_per_second / ONION_PACKET_BYTES) as u64;
    assert!(packets * 1200 * 8 >= paid.encoder_bits_per_second);
    assert!(paid.total_bytes_per_second <= 1024 * 1024);
}

#[test]
fn an_anonymous_call_leaves_the_onion_room_for_video_beside_audio() {
    let anonymous = CallRoute {
        waits: true,
        ..CallRoute::default()
    };
    let ms = audio_packet_ms(&anonymous).expect("an anonymous call asks for longer packets");
    let budget = capacity(carrier(&onion(false), PeerTransport::None));
    let audio = (1000 / ms) as usize * ONION_PACKET_BYTES;
    assert!(
        audio + budget.video_bytes_per_second <= budget.total_bytes_per_second,
        "audio at {ms} ms takes {audio} bytes/s of {}",
        budget.total_bytes_per_second
    );
    assert_eq!(audio_packet_ms(&onion(true)), Some(ms), "paid relays too");
    assert_eq!(audio_packet_ms(&CallRoute::default()), None);
}
