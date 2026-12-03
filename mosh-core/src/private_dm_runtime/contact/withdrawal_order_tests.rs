//! Withdrawals that reach the owner out of order with the opener's other
//! frames (ADR 0056, "Request states"): late, early, or after a newer
//! request.
use super::delivery_tests::{copy_of_request_frame, deliver_late};
use super::limit_tests::step;
use super::tests::{open, requests, restarted};
use super::withdrawal_tests::{accept_unheard, delivered, owed, MINUTE_MS};
use super::*;
use crate::contact_address::ContactRequestStatus;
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
