//! An opener that withdraws its request (ADR 0056, "Request states"): the
//! withdrawal reaches the owner, however long the owner was offline, and
//! removes the request there, with the invitation an Accept minted.
use super::delivery_tests::{copy_of_request_frame, deliver_late};
use super::limit_tests::{accepted_chat, step};
use super::tests::{installation, open, requests, restarted, Installation};
use super::*;
use crate::contact_address::{
    seal_opener, seal_owner, ContactLink, ContactRequestStatus, OpenerFrame, OutgoingRequest,
    OwnerFrame, WITHDRAW_FRAME_ID,
};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::transport::ContactRoutes;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

pub(super) const MINUTE_MS: u64 = 60_000;
const DAY_MS: u64 = 24 * 60 * MINUTE_MS;

pub(super) fn incoming(owner: &mut Installation) -> Vec<String> {
    requests(owner)
        .into_iter()
        .filter(|request| request.incoming)
        .map(|request| request.request_id)
        .collect()
}

fn room(link: &str) -> String {
    ContactLink::parse(link).unwrap().route().room()
}

/// `opener`'s only outgoing request.
fn sent_request(opener: &mut Installation) -> OutgoingRequest {
    let book = opener.runtime.contact_book().unwrap();
    let request = book.sent.outgoing().next().cloned();
    request.unwrap()
}

/// A withdrawal of `request` sealed to `to` and signed with `seed`.
fn sealed_withdrawal(request: &OutgoingRequest, seed: &[u8; 32], to: &ContactLink) -> Vec<u8> {
    seal_opener(
        &OpenerFrame::Withdraw(request.intro.clone()),
        &SigningKey::from_bytes(seed),
        &to.address_key,
        &to.seal_key,
    )
    .unwrap()
}

/// A withdrawal of `opener`'s only outgoing request, sealed to its address
/// and signed by `signer`, or by its own request key when `None`.
pub(super) fn withdrawal_frame(opener: &mut Installation, signer: Option<[u8; 32]>) -> Vec<u8> {
    let request = sent_request(opener);
    let seed = signer.unwrap_or(request.request_seed);
    sealed_withdrawal(&request, &seed, &request.address())
}

/// The withdrawals `opener` still owes.
pub(super) fn owed(opener: &mut Installation) -> usize {
    opener
        .runtime
        .contact_book()
        .unwrap()
        .sent
        .withdrawals()
        .count()
}

/// Accepts `request` on `owner` with its answers lost, so the opener never
/// learns of the Accept; returns the invitation it minted.
pub(super) fn accept_unheard(net: &MemoryNet, owner: &mut Installation, request: &str) -> String {
    net.refuse_publishes(&owner.peer, true);
    owner
        .runtime
        .accept_contact_request(request)
        .unwrap()
        .chat_session_id
        .unwrap()
}

/// An owner showing its address and an opener whose request it holds.
pub(super) fn delivered(
    net: &Arc<MemoryNet>,
    dir: &TempDirectory,
) -> (Installation, Installation, String) {
    let mut owner = installation(net, dir, 1);
    let mut opener = installation(net, dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    step(&mut [&mut owner, &mut opener], now_ms());
    assert_eq!(incoming(&mut owner), [request]);
    (owner, opener, link)
}

#[test]
fn a_withdrawn_request_leaves_the_owner_and_stays_out() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    let (address, late_copy) = copy_of_request_frame(&mut opener);

    opener.runtime.delete_contact_request(&request).unwrap();
    assert!(requests(&mut opener).is_empty());
    step(&mut [&mut owner, &mut opener], now_ms());
    assert!(incoming(&mut owner).is_empty(), "the owner still lists it");
    assert_eq!(
        owner.runtime.accept_contact_request(&request),
        Err(ContactAddressError::MissingRequest)
    );
    assert!(
        !net.on_contact_route(&opener.peer, &room(&link)),
        "an acknowledged withdrawal leaves the route"
    );

    deliver_late(&net, &opener.peer, &address, &late_copy);
    step(&mut [&mut owner], now_ms());
    assert!(
        incoming(&mut owner).is_empty(),
        "a late copy brought it back"
    );
}

#[test]
fn a_withdrawal_reaches_an_owner_that_was_offline() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-offline");
    let (owner, mut opener, link) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    let now = now_ms();
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&request).unwrap();
    step(&mut [&mut opener], now + MINUTE_MS);
    assert!(net.on_contact_route(&opener.peer, &room(&link)));

    let mut owner = restarted(&net, owner);
    step(&mut [&mut owner, &mut opener], now + 3 * MINUTE_MS);
    assert!(incoming(&mut owner).is_empty(), "the owner still lists it");
    assert!(!net.on_contact_route(&opener.peer, &room(&link)));
}

#[test]
fn a_withdrawal_outlives_an_opener_restart() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-restart");
    let (owner, mut opener, link) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    let now = now_ms();
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&request).unwrap();

    let mut opener = restarted(&net, opener);
    assert!(requests(&mut opener).is_empty());
    let mut owner = restarted(&net, owner);
    step(&mut [&mut owner, &mut opener], now + 3 * MINUTE_MS);
    assert!(incoming(&mut owner).is_empty(), "the owner still lists it");
    assert!(!net.on_contact_route(&opener.peer, &room(&link)));
}

#[test]
fn an_accepted_request_withdrawn_before_the_opener_joined_takes_its_invitation_along() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-accepting");
    let (mut owner, mut opener, _) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    let minted = accept_unheard(&net, &mut owner, &request);

    opener.runtime.delete_contact_request(&request).unwrap();
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now);
    assert!(incoming(&mut owner).is_empty());
    assert!(
        owner.runtime.poll_session(&minted).is_err(),
        "the invitation was withdrawn"
    );

    net.refuse_publishes(&owner.peer, false);
    step(&mut [&mut owner, &mut opener], now + 2 * MINUTE_MS);
    assert!(opener.runtime.list_sessions().unwrap().sessions.is_empty());
    assert!(owner.runtime.list_sessions().unwrap().sessions.is_empty());
}

/// A withdrawal always cancels an Accept: asking again, even past an owner
/// that was offline, starts a fresh request that waits for a new Accept.
#[test]
fn asking_again_after_a_withdrawal_needs_a_new_accept_even_past_an_offline_owner() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-ask-again");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let first = requests(&mut opener)[0].request_id.clone();
    let minted = accept_unheard(&net, &mut owner, &first);
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&first).unwrap();
    let second = open(&mut opener, &link, "Боря");

    let mut owner = restarted(&net, owner);
    net.refuse_publishes(&owner.peer, false);
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    step(&mut [&mut owner, &mut opener], now + 2 * MINUTE_MS);
    let held = requests(&mut owner);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].request_id, second);
    assert_eq!(held[0].status, ContactRequestStatus::Pending);
    assert!(owner.runtime.poll_session(&minted).is_err());
    assert!(opener.runtime.list_sessions().unwrap().sessions.is_empty());
}

#[test]
fn a_withdrawal_of_a_request_that_became_a_chat_changes_nothing() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-chat");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let now = now_ms();
    let chat = accepted_chat(&net, &mut owner, &mut opener, &link, now);
    let late_withdrawal = withdrawal_frame(&mut opener, None);
    let request = requests(&mut opener)[0].request_id.clone();

    opener.runtime.delete_contact_request(&request).unwrap();
    let address = ContactLink::parse(&link).unwrap();
    deliver_late(&net, &opener.peer, &address, &late_withdrawal);
    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    for side in [&mut owner, &mut opener] {
        let chats = side.runtime.list_sessions().unwrap().sessions;
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].session_id, chat);
    }
}

#[test]
fn only_the_opener_can_withdraw_its_request() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-forged");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let forged = withdrawal_frame(&mut opener, Some([7; 32]));
    let address = ContactLink::parse(&link).unwrap();

    deliver_late(&net, "intruder", &address, &forged);
    step(&mut [&mut owner], now_ms());
    assert_eq!(incoming(&mut owner).len(), 1, "a forged withdrawal took it");
}

/// A withdrawal counts only on the address generation its request came
/// through.
#[test]
fn a_withdrawal_on_another_address_generation_is_dropped() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-generation");
    let (mut owner, mut opener, _) = delivered(&net, &dir);
    let reset = owner.runtime.reset_contact_address().unwrap();
    let request = sent_request(&mut opener);
    let elsewhere = ContactLink::parse(&reset).unwrap();
    let sealed = sealed_withdrawal(&request, &request.request_seed, &elsewhere);

    deliver_late(&net, "relay", &elsewhere, &sealed);
    step(&mut [&mut owner], now_ms());
    assert_eq!(incoming(&mut owner).len(), 1, "the withdrawal took it");
}

/// Only an acknowledgement that names the withdrawn request ends the
/// withdrawal.
#[test]
fn a_reply_naming_another_request_leaves_the_withdrawal_owed() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-other-reply");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let request = sent_request(&mut opener);
    let id = request.intro.request_id;
    net.refuse_publishes(&owner.peer, true);
    opener
        .runtime
        .delete_contact_request(&hex::encode(id))
        .unwrap();
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now);
    assert_eq!(owed(&mut opener), 1);
    let address = ContactLink::parse(&link).unwrap();
    let keys = owner
        .runtime
        .contact_book()
        .unwrap()
        .address
        .keyring()
        .keys_for(&hex::encode(address.address_key))
        .unwrap();
    let route = address.route();
    let relay = net.endpoint("relay");
    // The relay holds the owner's host key for the route, as an owner
    // device does.
    let installation = owner
        .runtime
        .contact_book()
        .unwrap()
        .installation()
        .to_string();
    relay
        .host(&route.room(), &keys.host_of(&installation).to_bytes(), &[])
        .unwrap();
    let acknowledge = |request_id| {
        let ack = OwnerFrame::Ack {
            request_id,
            frame_id: WITHDRAW_FRAME_ID.into(),
            met: None,
        };
        let sealed = seal_owner(&ack, &keys, &request.intro.reply_key).unwrap();
        relay
            .publish(&route.room(), &route.reply_channel(&id), &sealed)
            .unwrap();
    };

    acknowledge([9; 16]);
    step(&mut [&mut opener], now + MINUTE_MS);
    assert_eq!(owed(&mut opener), 1, "a reply for another request ended it");
    acknowledge(id);
    step(&mut [&mut opener], now + 2 * MINUTE_MS);
    assert_eq!(owed(&mut opener), 0);
}

#[test]
fn a_withdrawal_no_owner_answers_expires_and_leaves_the_route() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-expiry");
    let (owner, mut opener, link) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    let now = now_ms();
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&request).unwrap();

    step(&mut [&mut opener], now + 29 * DAY_MS);
    assert!(net.on_contact_route(&opener.peer, &room(&link)));
    step(&mut [&mut opener], now + 31 * DAY_MS);
    assert!(!net.on_contact_route(&opener.peer, &room(&link)));
    assert_eq!(owed(&mut opener), 0);
}

/// While the owner was offline the opener withdrew, asked again and
/// withdrew that request too. Each withdrawal is owed until an owner device
/// answers it: the request the owner held goes, the one it never saw stays
/// out, and the route is left once both are acknowledged.
#[test]
fn every_withdrawal_reaches_the_owner_after_asking_again() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-again");
    let (owner, mut opener, link) = delivered(&net, &dir);
    let first = requests(&mut opener)[0].request_id.clone();
    let now = now_ms();
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&first).unwrap();
    let second = open(&mut opener, &link, "Боря");
    opener.runtime.delete_contact_request(&second).unwrap();
    step(&mut [&mut opener], now + MINUTE_MS);
    assert_eq!(owed(&mut opener), 2);

    let mut owner = restarted(&net, owner);
    step(&mut [&mut owner, &mut opener], now + 3 * MINUTE_MS);
    assert!(incoming(&mut owner).is_empty(), "the owner still lists one");
    assert!(!net.on_contact_route(&opener.peer, &room(&link)));
    assert_eq!(owed(&mut opener), 0);
}

#[test]
fn a_blocked_opener_hears_nothing_back_from_its_withdrawal() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-blocked");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let request = requests(&mut opener)[0].request_id.clone();
    owner.runtime.block_contact_request(&request).unwrap();
    let id = super::request_id(&request).unwrap();
    let replies = ContactLink::parse(&link)
        .unwrap()
        .route()
        .reply_channel(&id);
    let answered = net.publish_attempts(&owner.peer, &replies);

    opener.runtime.delete_contact_request(&request).unwrap();
    step(&mut [&mut owner, &mut opener], now_ms() + MINUTE_MS);
    assert_eq!(
        net.publish_attempts(&owner.peer, &replies),
        answered,
        "the acknowledgement would tell the opener the owner is there"
    );
}
