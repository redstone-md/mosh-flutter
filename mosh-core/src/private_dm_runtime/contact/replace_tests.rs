//! An opener on a build without withdrawals that dropped its request and
//! asked again (ADR 0056, "Limits"): the new request replaces its undecided
//! one on the address, a pending one with its texts, an accepting one
//! keeping the Accept. A replacement takes a bucket token but no pending
//! slot. A withdrawal that reaches the owner closes the old request instead
//! (`withdrawal_tests`).
use super::delivery_tests::{copy_of_request_frame, deliver_late};
use super::limit_tests::{step, Forged};
use super::pending_limit_tests::fill;
use super::tests::{bodies, installation, open, requests, restarted, Installation};
use super::*;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

const MINUTE_MS: u64 = 60_000;

fn held(owner: &mut Installation) -> Vec<String> {
    requests(owner)
        .into_iter()
        .map(|request| request.request_id)
        .collect()
}

/// While `owner` is offline, the opener drops `old` without withdrawing it
/// there, as a build without withdrawals does, and opens `link` again,
/// writing `body` in the new request. The owner comes back to the new
/// request alone.
fn ask_again(
    net: &Arc<MemoryNet>,
    owner: Installation,
    opener: &mut Installation,
    link: &str,
    old: &str,
    body: &str,
) -> (Installation, String) {
    net.take_offline(&owner.peer);
    opener.runtime.delete_contact_request(old).unwrap();
    opener
        .runtime
        .contact_book()
        .unwrap()
        .sent
        .remove_withdrawal(&super::request_id(old).unwrap())
        .unwrap();
    let again = open(opener, link, "Боря");
    opener
        .runtime
        .send_contact_request_text(&again, body.into())
        .unwrap();
    (restarted(net, owner), again)
}

fn chat_texts(installation: &mut Installation, session: &str) -> Vec<String> {
    bodies(installation, session)
        .into_iter()
        .map(|(_, body, _)| body)
        .collect()
}

#[test]
fn a_new_request_from_the_same_opener_replaces_its_pending_one() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-pending");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let first = open(&mut opener, &link, "Боря");
    opener
        .runtime
        .send_contact_request_text(&first, "до".into())
        .unwrap();
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    let (address, late_copy) = copy_of_request_frame(&mut opener);
    let (mut owner, second) = ask_again(&net, owner, &mut opener, &link, &first, "после");
    step(&mut [&mut owner], start);
    Forged::new(&net, &link, 100, "Вера").ask();
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS);
    let ids = held(&mut owner);
    assert_eq!(ids.len(), 2, "another opener's request stays");
    assert!(ids.contains(&second) && !ids.contains(&first));

    owner.runtime.accept_contact_request(&second).unwrap();
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS);
    let chat = opener.runtime.list_sessions().unwrap().sessions[0]
        .session_id
        .clone();
    assert_eq!(chat_texts(&mut owner, &chat), ["после"]);

    deliver_late(&net, &opener.peer, &address, &late_copy);
    step(&mut [&mut owner], start + 2 * MINUTE_MS);
    assert!(
        !held(&mut owner).contains(&first),
        "a late copy of the withdrawn request stays out"
    );
}

#[test]
fn a_new_request_from_the_same_opener_takes_over_its_accept() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-accepting");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    // The owner's answers are lost: the opener never learns of the Accept.
    net.refuse_publishes(&owner.peer, true);
    let first = open(&mut opener, &link, "Боря");
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    owner.runtime.accept_contact_request(&first).unwrap();

    let (mut owner, _) = ask_again(&net, owner, &mut opener, &link, &first, "после");
    net.refuse_publishes(&owner.peer, false);
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS);
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS + 2_000);

    let chats = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(chats.len(), 1, "the invitation reached the new request");
    assert_eq!(owner.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(requests(&mut owner).is_empty());
    assert!(owner.runtime.list_pending_invites().unwrap().is_empty());
    assert_eq!(chat_texts(&mut owner, &chats[0].session_id), ["после"]);
}

#[test]
fn a_replacement_cut_short_after_its_tombstone_keeps_the_carried_accept() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-interrupted");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    net.refuse_publishes(&owner.peer, true);
    let first = open(&mut opener, &link, "Боря");
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    owner.runtime.accept_contact_request(&first).unwrap();
    let older = request_id(&first).unwrap();
    let book = owner.runtime.contact_book().unwrap();
    let accepted = book.requests.incoming_request(&older).unwrap().clone();
    drop(book);
    let (mut owner, _) = ask_again(&net, owner, &mut opener, &link, &first, "после");
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS);
    // The replacement stopped after the tombstone, before the older record
    // went: it is back, carrying the invitation the newer one took over.
    let mut book = owner.runtime.contact_book().unwrap();
    book.requests.save_incoming(accepted).unwrap();
    drop(book);

    net.refuse_publishes(&owner.peer, false);
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS + 2_000);
    step(&mut [&mut owner, &mut opener], start + MINUTE_MS + 4_000);
    let chats = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(chats.len(), 1, "the carried invitation still admits");
    assert_eq!(owner.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(requests(&mut owner).is_empty());
}

#[test]
fn a_replacement_waits_for_the_bucket() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-bucket");
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let openers: Vec<Forged> = (0..5)
        .map(|index| Forged::new(&net, &link, 100 + index, &format!("Гость {index}")))
        .collect();
    for opener in &openers {
        opener.ask();
    }
    let start = now_ms();
    step(&mut [&mut owner], start);
    let old = hex::encode(openers[0].intro.request_id);
    let again = openers[0].reask();
    let new = hex::encode(again.intro.request_id);

    again.ask();
    step(&mut [&mut owner], start + 1_000);
    assert!(held(&mut owner).contains(&old), "the bucket is empty");
    again.ask();
    step(&mut [&mut owner], start + MINUTE_MS);
    let ids = held(&mut owner);
    assert_eq!(ids.len(), 5);
    assert!(ids.contains(&new) && !ids.contains(&old));
}

#[test]
fn at_50_pending_requests_an_opener_may_still_ask_again() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-at-cap");
    let mut owner = installation(&net, &dir, 1);
    let mut waiting = installation(&net, &dir, 2);
    let (first, _, now) = fill(&net, &mut owner, &mut waiting, now_ms());
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();

    let (mut owner, second) = ask_again(&net, owner, &mut waiting, &link, &first, "после");
    step(&mut [&mut owner, &mut waiting], now + MINUTE_MS);
    let ids = held(&mut owner);
    assert_eq!(ids.len(), 50);
    assert!(ids.contains(&second) && !ids.contains(&first));
}

/// A replaced request only has to outlive its late copies, so its id stays
/// out for a day; a deleted one stays out for 30 days.
#[test]
fn a_replaced_request_stays_out_for_a_day_and_a_deleted_one_for_30_days() {
    const DAY_MS: u64 = 24 * 60 * MINUTE_MS;
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-replace-expiry");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let first = open(&mut opener, &link, "Боря");
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    let (mut owner, second) = ask_again(&net, owner, &mut opener, &link, &first, "после");
    let replaced_at = start + MINUTE_MS;
    step(&mut [&mut owner, &mut opener], replaced_at);
    owner.runtime.delete_contact_request(&second).unwrap();

    let book = crate::contact_address::shared_book(&owner.store).unwrap();
    let book = crate::contact_address::lock(&book);
    let [first, second] = [&first, &second].map(|id| super::request_id(id).unwrap());
    assert!(book.decisions.deleted(&first, replaced_at + DAY_MS - 1));
    assert!(!book.decisions.deleted(&first, replaced_at + DAY_MS));
    assert!(book.decisions.deleted(&second, start + 29 * DAY_MS));
}
