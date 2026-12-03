//! Withdrawals that reach the owner out of order with the opener's other
//! frames (ADR 0056, "Request states"): late, early, or after a newer
//! request.
use super::delivery_tests::{copy_of_request_frame, deliver_late};
use super::limit_tests::step;
use super::tests::{installation, open, requests, restarted};
use super::withdrawal_tests::{
    accept_unheard, delivered, incoming, owed, withdrawal_frame, MINUTE_MS,
};
use super::*;
use crate::contact_address::{ContactLink, ContactRequestStatus};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

/// The opener withdrew its accepted request and asked again while the owner
/// was offline. Back online, the owner hears the new request before the
/// withdrawal, so the new one takes the Accept over; the withdrawal still
/// cancels it.
#[test]
fn a_withdrawal_after_the_newer_request_still_cancels_the_accept() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-after-newer");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let old = requests(&mut opener)[0].request_id.clone();
    let minted = accept_unheard(&net, &mut owner, &old);
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&old).unwrap();
    let new = open(&mut opener, &link, "Боря");
    let (address, new_frame) = copy_of_request_frame(&mut opener);

    let mut owner = restarted(&net, owner);
    let now = now_ms();
    step(&mut [&mut owner], now);
    deliver_late(&net, "relay", &address, &new_frame);
    step(&mut [&mut owner], now);
    let held = requests(&mut owner);
    assert_eq!(held[0].status, ContactRequestStatus::Accepting);

    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    net.refuse_publishes(&owner.peer, false);
    step(&mut [&mut owner, &mut opener], now + 3 * MINUTE_MS);
    let held = requests(&mut owner);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].request_id, new);
    assert_eq!(held[0].status, ContactRequestStatus::Pending);
    assert!(owner.runtime.poll_session(&minted).is_err());
    assert!(opener.runtime.list_sessions().unwrap().sessions.is_empty());
    assert_eq!(owed(&mut opener), 0);
}

/// A late copy of an old withdrawal touches neither the opener's newer
/// request nor the Accept the owner gave it.
#[test]
fn a_late_withdrawal_of_an_older_request_leaves_the_newer_one() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-late");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let old = requests(&mut opener)[0].request_id.clone();
    let late = withdrawal_frame(&mut opener, None);
    opener.runtime.delete_contact_request(&old).unwrap();
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now);
    assert!(incoming(&mut owner).is_empty());
    let new = open(&mut opener, &link, "Боря");
    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    let minted = accept_unheard(&net, &mut owner, &new);

    let address = ContactLink::parse(&link).unwrap();
    deliver_late(&net, "relay", &address, &late);
    step(&mut [&mut owner], now + 2 * MINUTE_MS);
    let held = requests(&mut owner);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].request_id, new);
    assert_eq!(held[0].status, ContactRequestStatus::Accepting);
    assert_eq!(held[0].chat_session_id.as_deref(), Some(minted.as_str()));
}

/// The withdrawal overtook its request: the owner keeps a tombstone of the
/// id it never held and refuses the request when it comes.
#[test]
fn a_request_that_arrives_after_its_withdrawal_stays_out() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-early");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    net.take_offline(&owner.peer);
    let request = open(&mut opener, &link, "Боря");
    let (address, request_frame) = copy_of_request_frame(&mut opener);
    opener.runtime.delete_contact_request(&request).unwrap();

    let mut owner = restarted(&net, owner);
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    assert_eq!(owed(&mut opener), 0, "the owner took the withdrawal");
    deliver_late(&net, "relay", &address, &request_frame);
    step(&mut [&mut owner], now + 2 * MINUTE_MS);
    assert!(incoming(&mut owner).is_empty(), "the request came back");
}

/// The opener, reinstalled, asked again without withdrawing its accepted
/// request, so the new one took the Accept over. Withdrawing that one
/// cancels the Accept too, even when the owner hears the request after it
/// first.
#[test]
fn withdrawing_a_request_that_took_an_accept_over_cancels_it() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-withdraw-took-over");
    let (mut owner, mut opener, link) = delivered(&net, &dir);
    let first = requests(&mut opener)[0].request_id.clone();
    let minted = accept_unheard(&net, &mut owner, &first);
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(&first).unwrap();
    let mut book = opener.runtime.contact_book().unwrap();
    book.sent
        .remove_withdrawal(&request_id(&first).unwrap())
        .unwrap();
    drop(book);
    open(&mut opener, &link, "Боря");
    let mut owner = restarted(&net, owner);
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now + MINUTE_MS);
    assert_eq!(
        requests(&mut owner)[0].status,
        ContactRequestStatus::Accepting
    );

    net.take_offline(&owner.peer);
    let second = requests(&mut opener)[0].request_id.clone();
    opener.runtime.delete_contact_request(&second).unwrap();
    let third = open(&mut opener, &link, "Боря");
    let (address, third_frame) = copy_of_request_frame(&mut opener);
    let mut owner = restarted(&net, owner);
    step(&mut [&mut owner], now + MINUTE_MS);
    deliver_late(&net, "relay", &address, &third_frame);
    step(&mut [&mut owner], now + MINUTE_MS);
    step(&mut [&mut owner, &mut opener], now + 3 * MINUTE_MS);
    let held = requests(&mut owner);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].request_id, third);
    assert_eq!(held[0].status, ContactRequestStatus::Pending);
    assert!(owner.runtime.poll_session(&minted).is_err());
}
