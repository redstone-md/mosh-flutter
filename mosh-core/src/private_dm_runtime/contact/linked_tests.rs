//! Two owner devices of one account on the memory network. Their address
//! books exchange pages directly, standing in for the device metadata a
//! device-link runtime carries.
use super::limit_tests::step;
use super::tests::{installation, open, requests, restarted, service, Installation};
use super::withdrawal_tests::{accept_unheard, owed, MINUTE_MS};
use super::*;
use crate::contact_address::{lock, shared_book, ContactLink, ContactRequestStatus};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

/// One sync round each way, every page of it.
pub(super) fn sync(first: &Installation, second: &Installation) {
    crate::contact_address::tests::sync_books(&first.store, &second.store);
}

/// Pulls `from`'s pages into `into` as the device-link runtime does, with
/// service steps of `into` between pages but not after the last; returns
/// how many pages came.
fn pull_page_by_page(into: &mut Installation, from: &Installation) -> usize {
    let books = [&*into, from].map(|device| shared_book(&device.store).unwrap());
    let mut after = None;
    for pages in 1.. {
        let page = lock(&books[1]).export_sync(after.as_deref(), now_ms());
        match lock(&books[0]).merge_sync(page, now_ms()).unwrap() {
            Some(next) => after = Some(next),
            None => return pages,
        }
        service(&mut [&mut *into]);
    }
    unreachable!("a pull ends")
}

struct Account {
    first: Installation,
    second: Installation,
    link: String,
}

/// Two linked owner devices showing one address, both hosting its route,
/// each at its own onion. The roster names both, as the device-link
/// runtime tells each book.
fn account(net: &Arc<MemoryNet>, dir: &TempDirectory) -> Account {
    let mut first = installation(net, dir, 1);
    let mut second = installation(net, dir, 2);
    let roster = [first.peer.clone(), second.peer.clone()];
    for device in [&mut first, &mut second] {
        let mut book = device.runtime.contact_book().unwrap();
        book.bind_account("account", &roster).unwrap();
        // The sibling answered the first pull with no address yet.
        book.heard_from_sibling();
    }
    let link = first.runtime.ensure_contact_address("Аня").unwrap();
    sync(&first, &second);
    assert_eq!(second.runtime.ensure_contact_address("Аня").unwrap(), link);
    Account {
        first,
        second,
        link,
    }
}

fn pending_ids(device: &mut Installation) -> Vec<String> {
    requests(device)
        .into_iter()
        .filter(|request| request.incoming)
        .map(|request| request.request_id)
        .collect()
}

/// Accepts `request`, which `device` holds as its only one, and returns the
/// chat it minted.
fn accept(device: &mut Installation, request: &str) -> String {
    assert_eq!(pending_ids(device), [request]);
    let accepted = device.runtime.accept_contact_request(request).unwrap();
    assert_eq!(accepted.status, ContactRequestStatus::Accepting);
    accepted.chat_session_id.unwrap()
}

#[test]
fn accepting_on_both_devices_at_once_gives_the_opener_one_chat_and_closes_the_other_invitation() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-accept");
    let Account {
        mut first,
        mut second,
        link,
    } = account(&net, &dir);
    let mut opener = installation(&net, &dir, 3);
    for owner in [&first, &second] {
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    }
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut first, &mut second, &mut opener]);
    let minted = [&mut first, &mut second].map(|device| accept(device, &request));
    assert_ne!(minted[0], minted[1]);
    for _ in 0..3 {
        service(&mut [&mut opener, &mut first, &mut second]);
    }
    let admitted_on = [&mut first, &mut second].map(|device| requests(device).is_empty());
    assert_eq!(
        admitted_on.iter().filter(|admitted| **admitted).count(),
        1,
        "the device whose invitation the opener took retires the request"
    );
    let chats = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(chats.len(), 1, "the opener joins one chat");
    let chat = chats[0].session_id.clone();
    assert!(minted.contains(&chat));

    sync(&first, &second);
    service(&mut [&mut opener, &mut first, &mut second]);
    for device in [&mut first, &mut second] {
        assert!(requests(device).is_empty(), "{:?}", requests(device));
        assert!(device.runtime.list_pending_invites().unwrap().is_empty());
    }
    let unused = minted.iter().find(|session| **session != chat).unwrap();
    let unused_on = if minted[0] == *unused {
        &mut first
    } else {
        &mut second
    };
    assert!(
        unused_on.runtime.poll_session(unused).is_err(),
        "the other device withdrew its own invitation"
    );
    assert_eq!(opener.runtime.list_sessions().unwrap().sessions.len(), 1);
}

#[test]
fn a_block_on_one_device_keeps_the_opener_out_through_the_other() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-block");
    let Account {
        mut first,
        mut second,
        link,
    } = account(&net, &dir);
    let mut blocked = installation(&net, &dir, 3);
    let mut deleted = installation(&net, &dir, 4);
    let spam = open(&mut blocked, &link, "Вера");
    let old = open(&mut deleted, &link, "Гена");
    service(&mut [&mut first, &mut second, &mut blocked, &mut deleted]);
    first.runtime.block_contact_request(&spam).unwrap();
    first.runtime.delete_contact_request(&old).unwrap();
    sync(&first, &second);
    assert!(
        pending_ids(&mut second).is_empty(),
        "decided on the sibling"
    );

    net.take_offline(&first.peer);
    blocked.runtime.delete_contact_request(&spam).unwrap();
    open(&mut blocked, &link, "Вера");
    let mut later = installation(&net, &dir, 5);
    let control = open(&mut later, &link, "Дина");
    service(&mut [&mut second, &mut blocked, &mut deleted, &mut later]);
    assert_eq!(
        pending_ids(&mut second),
        [control],
        "only the later opener gets through; the blocked one and the deleted repeats stay out"
    );
}

/// The opener asked, was accepted on one device, withdrew and asked again
/// while that device was offline, and the other device stored the new
/// request. Once the devices sync, both keep only the newer request, with
/// the Accept carried over, and the older id stays out.
#[test]
fn two_requests_of_one_opener_from_two_devices_merge_into_the_newer() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-replace");
    let Account {
        mut first,
        second,
        link,
    } = account(&net, &dir);
    let mut opener = installation(&net, &dir, 3);
    net.take_offline(&second.peer);
    let old = open(&mut opener, &link, "Боря");
    service(&mut [&mut first, &mut opener]);
    first.runtime.accept_contact_request(&old).unwrap();

    net.take_offline(&first.peer);
    let mut second = restarted(&net, second);
    opener.runtime.delete_contact_request(&old).unwrap();
    let new = open(&mut opener, &link, "Боря");
    for _ in 0..6 {
        for device in [&mut second, &mut opener] {
            device.runtime.drain_inbound_at(now_ms() + 60_000);
        }
    }
    net.take_offline(&opener.peer);
    let mut first = restarted(&net, first);
    for _ in 0..2 {
        sync(&first, &second);
        service(&mut [&mut first, &mut second]);
    }

    let old_id = super::request_id(&old).unwrap();
    for device in [&mut first, &mut second] {
        let pending = requests(device);
        assert_eq!(pending.len(), 1, "{pending:?}");
        assert_eq!(pending[0].request_id, new);
        assert_eq!(pending[0].status, ContactRequestStatus::Accepting);
        assert!(lock(&shared_book(&device.store).unwrap())
            .decisions
            .deleted(&old_id, now_ms()));
    }
}

/// The opener withdrew the request the first device accepted unheard and
/// asked again, with ten long texts, while that device was offline; the
/// second device took the withdrawal and the new request. Returns the
/// account, its first device offline, with the invitation the Accept
/// minted and the new request.
fn withdrawn_and_asked_again(
    net: &Arc<MemoryNet>,
    dir: &TempDirectory,
) -> (Account, String, String) {
    let Account {
        mut first,
        second,
        link,
    } = account(net, dir);
    let mut opener = installation(net, dir, 3);
    net.take_offline(&second.peer);
    let old = open(&mut opener, &link, "Боря");
    service(&mut [&mut first, &mut opener]);
    let minted = accept_unheard(net, &mut first, &old);

    net.take_offline(&first.peer);
    let mut second = restarted(net, second);
    opener.runtime.delete_contact_request(&old).unwrap();
    let new = open(&mut opener, &link, "Боря");
    for index in 0..10 {
        let body = index.to_string().repeat(2_000);
        opener
            .runtime
            .send_contact_request_text(&new, body)
            .unwrap();
    }
    step(&mut [&mut second, &mut opener], now_ms() + MINUTE_MS);
    assert_eq!(
        owed(&mut opener),
        0,
        "the second device took the withdrawal"
    );
    assert_eq!(pending_ids(&mut second), [new.as_str()]);
    net.take_offline(&opener.peer);
    let account = Account {
        first,
        second,
        link,
    };
    (account, minted, new)
}

/// The second device's pages bring the new request before the withdrawn
/// one's tombstone, and the first device settles in between, so the new
/// request takes the Accept over. The tombstone cancels it: the invitation
/// is not sent again, and the new request waits for a fresh Accept.
#[test]
fn a_new_request_synced_before_the_withdrawal_does_not_keep_the_accept() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-withdraw-accepted");
    let (
        Account {
            first,
            second,
            link,
        },
        minted,
        new,
    ) = withdrawn_and_asked_again(&net, &dir);
    let mut first = restarted(&net, first);
    let mut second = second;
    net.refuse_publishes(&first.peer, false);
    assert!(pull_page_by_page(&mut first, &second) > 1);
    let replies = ContactLink::parse(&link)
        .unwrap()
        .route()
        .reply_channel(&super::request_id(&new).unwrap());
    let invited = net.publish_attempts(&first.peer, &replies);
    assert!(invited > 0, "the new request took the Accept over");
    first.runtime.drain_inbound_at(now_ms() + MINUTE_MS);
    assert_eq!(net.publish_attempts(&first.peer, &replies), invited);

    sync(&first, &second);
    service(&mut [&mut first, &mut second]);
    for device in [&mut first, &mut second] {
        let held = requests(device);
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(held[0].request_id, new);
        assert_eq!(held[0].status, ContactRequestStatus::Pending);
    }
    assert!(
        first.runtime.poll_session(&minted).is_err(),
        "the invitation was withdrawn"
    );
}

/// The request reached only the second device; the withdrawal reached only
/// the first. The first leaves a tombstone of the id it never held, and the
/// second drops the request once they sync.
#[test]
fn a_withdrawal_reaches_the_device_holding_the_request_through_its_sibling() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-withdraw");
    let Account {
        first,
        mut second,
        link,
    } = account(&net, &dir);
    let mut opener = installation(&net, &dir, 3);
    net.take_offline(&first.peer);
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut second, &mut opener]);
    assert_eq!(pending_ids(&mut second), [request.as_str()]);

    net.take_offline(&second.peer);
    let mut first = restarted(&net, first);
    service(&mut [&mut first]);
    opener.runtime.delete_contact_request(&request).unwrap();
    service(&mut [&mut first, &mut opener]);
    assert_eq!(owed(&mut opener), 0, "the first device acknowledged it");

    let mut second = restarted(&net, second);
    sync(&first, &second);
    service(&mut [&mut first, &mut second]);
    assert!(pending_ids(&mut second).is_empty());
}

/// Each owner device hosts the address at its own onion and the link names
/// both, so the device that accepts need not be the one the request came
/// through: the second device was offline at intake, learns the request
/// from its sibling and its Accept still reaches the opener.
#[test]
fn a_device_that_never_held_the_opener_s_stream_accepts_the_request() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-other-onion");
    let Account {
        mut first,
        second,
        link,
    } = account(&net, &dir);
    let mut opener = installation(&net, &dir, 3);
    net.take_offline(&second.peer);
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut first, &mut opener]);
    assert_eq!(pending_ids(&mut first), [request.as_str()]);

    net.take_offline(&first.peer);
    let mut second = restarted(&net, second);
    sync(&first, &second);
    net.link_both(&second.peer, &opener.peer, PeerTransport::Direct);
    let chat = accept(&mut second, &request);
    service(&mut [&mut second, &mut opener]);
    let chats = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(
        chats.len(),
        1,
        "the opener took the second device's invitation"
    );
    assert_eq!(chats[0].session_id, chat);
}

/// A device linked after the link was shared is not named in it, so the
/// opener never reaches it; its Accept travels to a named sibling through
/// the book, and that sibling hands the invitation to the opener.
#[test]
fn a_device_the_link_does_not_name_accepts_through_a_named_sibling() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-linked-unnamed");
    let Account {
        mut first, link, ..
    } = account(&net, &dir);
    let mut later = installation(&net, &dir, 4);
    let mut opener = installation(&net, &dir, 3);
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut first, &mut later, &mut opener]);
    let requests_channel = ContactLink::parse(&link).unwrap().route().request_channel();
    assert_eq!(net.room_frames_received(&later.peer, &requests_channel), 0);
    sync(&first, &later);
    net.link_both(&later.peer, &opener.peer, PeerTransport::Direct);
    let chat = accept(&mut later, &request);
    sync(&first, &later);
    service(&mut [&mut first, &mut later, &mut opener]);
    let chats = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(chats.len(), 1, "the named sibling relayed the invitation");
    assert_eq!(chats[0].session_id, chat);
}
