//! A request reaches an owner that comes online later (ADR 0056,
//! "Repeats"): the opener repeats on a back-off across restarts, the owner
//! answers every repeat, and nothing arrives twice. Time is the service
//! step's clock, driven through `drain_inbound_at`.
use super::tests::{bodies, installation, joined_chat, open, requests, restarted, Installation};
use super::*;
use crate::contact_address::{
    seal_opener, ContactLink, ContactRequestSnapshot, ContactRequestStatus, OpenerFrame,
};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::transport::AnonymousRooms;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

/// A few service rounds of every installation at the instant `now`.
fn step(installations: &mut [&mut Installation], now: u64) {
    for _ in 0..6 {
        for installation in installations.iter_mut() {
            installation.runtime.drain_inbound_at(now);
        }
    }
}

/// Steps every installation once a second for `seconds` from `from`, and
/// returns the instant of the last step.
fn run(installations: &mut [&mut Installation], from: u64, seconds: u64) -> u64 {
    for second in 0..=seconds {
        step(installations, from + second * 1_000);
    }
    from + seconds * 1_000
}

fn texts(request: &ContactRequestSnapshot) -> Vec<&str> {
    request
        .messages
        .iter()
        .map(|message| message.body.as_str())
        .collect()
}

fn write(opener: &mut Installation, request: &str, body: &str) {
    opener
        .runtime
        .send_contact_request_text(request, body.into())
        .unwrap();
}

#[test]
fn a_request_written_while_the_owner_is_offline_arrives_when_it_returns() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-owner-offline");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    net.take_offline(&owner.peer);
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    let start = now_ms();
    let now = run(&mut [&mut opener], start, 90);
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Sending
    );

    let mut opener = restarted(&net, opener);
    let sent = requests(&mut opener);
    assert_eq!(sent[0].status, ContactRequestStatus::Sending);
    assert_eq!(texts(&sent[0]), ["Привет"], "the restart keeps the texts");
    write(&mut opener, &request, "Ты тут?");
    let mut owner = restarted(&net, owner);
    run(&mut [&mut owner, &mut opener], now, 120);

    let received = requests(&mut owner);
    assert_eq!(received.len(), 1);
    assert_eq!(texts(&received[0]), ["Привет", "Ты тут?"]);
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Delivered
    );
}

#[test]
fn an_unanswered_request_is_repeated_from_2_s_doubling_to_60_s() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-backoff");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    net.take_offline(&owner.peer);
    let channel = ContactLink::parse(&link).unwrap().route().request_channel();
    let peer = opener.peer.clone();
    let attempts = || net.publish_attempts(&peer, &channel);
    let before = now_ms();
    open(&mut opener, &link, "Боря");
    let after = now_ms();
    assert_eq!(attempts(), 1, "the open sends at once");
    step(&mut [&mut opener], before + 1_999);
    assert_eq!(attempts(), 1);
    let mut at = after + 2_000;
    step(&mut [&mut opener], at);
    assert_eq!(attempts(), 2, "the first repeat after 2 s");
    for gap in [4, 8, 16, 32, 60, 60] {
        let sent = attempts();
        step(&mut [&mut opener], at + gap * 1_000 - 1);
        assert_eq!(attempts(), sent, "not before {gap} s");
        at += gap * 1_000;
        step(&mut [&mut opener], at);
        assert_eq!(attempts(), sent + 1, "again after {gap} s");
    }
}

#[test]
fn a_text_written_after_a_long_wait_is_repeated_from_2_s_again() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-late-text");
    let (mut owner, mut opener, link) = pair(&net, &dir);
    let request = open(&mut opener, &link, "Боря");
    // Idle repeats ran at 0, 2, 6, ... 182 and 242 s; the next is at 302 s.
    let now = run(&mut [&mut owner, &mut opener], now_ms(), 270);
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Delivered
    );
    net.take_offline(&owner.peer);
    let channel = ContactLink::parse(&link).unwrap().route().request_channel();
    write(&mut opener, &request, "Ты тут?");
    let sent = net.publish_attempts(&opener.peer, &channel);
    step(&mut [&mut opener], now + 2_000);
    assert_eq!(
        net.publish_attempts(&opener.peer, &channel),
        sent + 1,
        "the new text is repeated 2 s later, not a minute"
    );
}

/// A copy of `opener`'s request frame, as one still travelling the network.
pub(super) fn copy_of_request_frame(opener: &mut Installation) -> (ContactLink, Vec<u8>) {
    let request = opener
        .runtime
        .contact_book()
        .unwrap()
        .sent
        .outgoing()
        .next()
        .cloned()
        .unwrap();
    let address = request.address();
    let sealed = seal_opener(
        &OpenerFrame::Request(request.intro.clone()),
        &SigningKey::from_bytes(&request.request_seed),
        &address.address_key,
        &address.seal_key,
    )
    .unwrap();
    (address, sealed)
}

/// Delivers `sealed` to the hosts of `address` as `peer` would.
pub(super) fn deliver_late(net: &Arc<MemoryNet>, peer: &str, address: &ContactLink, sealed: &[u8]) {
    let route = address.route();
    let late = net.endpoint(peer);
    late.join(&route.room(), &address.host_key, &[]).unwrap();
    late.publish(&route.room(), &route.request_channel(), sealed)
        .unwrap();
    late.leave(&route.room(), &[]);
}

fn chat_texts(installation: &mut Installation, session: &str) -> Vec<String> {
    bodies(installation, session)
        .into_iter()
        .map(|(_, body, _)| body)
        .collect()
}

/// An owner and an opener that can reach each other once both are online.
fn pair(net: &Arc<MemoryNet>, dir: &TempDirectory) -> (Installation, Installation, String) {
    let mut owner = installation(net, dir, 1);
    let opener = installation(net, dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    (owner, opener, link)
}

#[test]
fn repeated_frames_leave_one_request_with_each_text_once() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-no-duplicates");
    let (mut owner, mut opener, link) = pair(&net, &dir);
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    write(&mut opener, &request, "Это Боря");
    // Acknowledgements are lost, so the opener repeats every frame, also
    // across an owner restart.
    net.refuse_publishes(&owner.peer, true);
    let now = run(&mut [&mut owner, &mut opener], now_ms(), 120);
    let mut owner = restarted(&net, owner);
    let now = run(&mut [&mut owner, &mut opener], now, 120);
    net.refuse_publishes(&owner.peer, false);
    run(&mut [&mut owner, &mut opener], now, 60);

    let received = requests(&mut owner);
    assert_eq!(received.len(), 1);
    assert_eq!(texts(&received[0]), ["Привет", "Это Боря"]);
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Delivered
    );
}

#[test]
fn an_accept_outlives_an_owner_restart_and_a_late_request_frame_is_ignored() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-accept-restart");
    let (mut owner, mut opener, link) = pair(&net, &dir);
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    let now = run(&mut [&mut owner, &mut opener], now_ms(), 1);
    let (address, late_copy) = copy_of_request_frame(&mut opener);
    // The invitation is lost, and the owner restarts while accepting.
    net.refuse_publishes(&owner.peer, true);
    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    let mut owner = restarted(&net, owner);
    net.refuse_publishes(&owner.peer, false);
    let now = run(&mut [&mut owner, &mut opener], now, 10);
    let id = joined_chat(&mut opener);
    assert!(requests(&mut owner).is_empty());
    for installation in [&mut owner, &mut opener] {
        assert_eq!(chat_texts(installation, &id), ["Привет"]);
    }

    let mut owner = restarted(&net, owner);
    step(&mut [&mut owner], now);
    deliver_late(&net, &opener.peer, &address, &late_copy);
    run(&mut [&mut owner], now, 5);
    assert!(
        requests(&mut owner).is_empty(),
        "a late request frame does not bring the request back, even after a restart"
    );
    assert_eq!(owner.runtime.list_sessions().unwrap().sessions.len(), 1);
}

#[test]
fn an_accept_made_while_the_opener_is_offline_becomes_the_chat_when_it_returns() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-opener-offline");
    let (mut owner, mut opener, link) = pair(&net, &dir);
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Delivered
    );

    net.take_offline(&opener.peer);
    let incoming = requests(&mut owner)[0].request_id.clone();
    let accepted = owner.runtime.accept_contact_request(&incoming).unwrap();
    assert_eq!(accepted.status, ContactRequestStatus::Accepting);
    // The owner's own repeats of the invitation back off to a minute.
    let now = run(&mut [&mut owner], start, 300);

    // The returning opener's repeats bring the invitation at once, without
    // waiting for the owner's next repeat.
    let mut opener = restarted(&net, opener);
    step(&mut [&mut owner, &mut opener], now);
    let id = joined_chat(&mut opener);
    run(&mut [&mut owner, &mut opener], now, 10);
    assert!(requests(&mut owner).is_empty());
    for installation in [&mut owner, &mut opener] {
        assert_eq!(chat_texts(installation, &id), ["Привет"]);
    }
}

#[test]
fn a_request_whose_publishes_fail_arrives_once_they_succeed() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-publish-fault");
    let (mut owner, mut opener, link) = pair(&net, &dir);
    net.fail_publishes(&opener.peer, true);
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    let now = run(&mut [&mut owner, &mut opener], now_ms(), 10);
    assert!(requests(&mut owner).is_empty());
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Sending
    );

    net.fail_publishes(&opener.peer, false);
    run(&mut [&mut owner, &mut opener], now, 60);
    assert_eq!(texts(&requests(&mut owner)[0]), ["Привет"]);
}
