//! Two installations' address books exchanging pages the way linked devices
//! do over device metadata.
use super::*;
use crate::contact_address::frames::{RequestIntro, RequestText};
use crate::contact_address::link::ContactLink;
use crate::contact_address::records::Accepted;
use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;
use std::sync::Arc;

const NOW: u64 = 1_000_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

struct Device {
    _directory: TempDirectory,
    book: AddressBook,
}

fn device(name: &str) -> Device {
    let directory = TempDirectory::new(name);
    let store = Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap();
    let mut book = AddressBook::open(Arc::new(store)).unwrap();
    book.bind_account("account", 1).unwrap();
    Device {
        _directory: directory,
        book,
    }
}

/// Pulls every page of `from` into `into`, as a sync round does. Every page
/// fits a device-metadata packet.
fn pull(into: &mut Device, from: &Device) {
    let mut after = None;
    loop {
        let page = from.book.export_sync(after.as_deref(), NOW);
        assert!(serde_json::to_vec(&page).unwrap().len() < 24_000);
        match into.book.merge_sync(page, NOW).unwrap() {
            Some(next) => after = Some(next),
            None => break,
        }
    }
}

fn exchange(first: &mut Device, second: &mut Device) {
    pull(first, second);
    pull(second, first);
    pull(first, second);
    assert_eq!(
        first.book.sync_digest(NOW),
        second.book.sync_digest(NOW),
        "the devices hold the same rows"
    );
}

fn request(id: u8, address: &str, texts: &[(&str, u64)]) -> IncomingRequest {
    IncomingRequest {
        intro: RequestIntro {
            request_id: [id; 16],
            opener: format!("opener-{id}"),
            name: "Боря".into(),
            reply_key: [1; 32],
            request_key: [2; 32],
            proof: Vec::new(),
        },
        texts: texts
            .iter()
            .map(|(body, sent_at_ms)| RequestText {
                message_id: format!("{id}-{body}"),
                body: body.to_string(),
                sent_at_ms: *sent_at_ms,
            })
            .collect(),
        received_ms: NOW,
        accepted: None,
        address: address.to_string(),
    }
}

fn bodies(device: &Device, id: u8) -> Vec<String> {
    device
        .book
        .incoming_request(&[id; 16])
        .map(|request| request.texts.iter().map(|t| t.body.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_linked_device_takes_the_address_and_shows_the_same_link_under_its_own_name() {
    let mut first = device("mosh-contact-sync-first");
    let mut second = device("mosh-contact-sync-second");
    let link = first.book.show("Аня").unwrap();
    pull(&mut second, &first);
    assert_eq!(second.book.link().as_deref(), Some(link.as_str()));
    assert_eq!(
        second.book.show("Anya").unwrap(),
        link,
        "another device's local name does not re-sign the account's link"
    );
    let renamed = first.book.show("Анна").unwrap();
    exchange(&mut first, &mut second);
    assert_eq!(second.book.link().as_deref(), Some(renamed.as_str()));
}

#[test]
fn two_addresses_created_apart_merge_into_one_and_a_reset_beats_both() {
    let mut first = device("mosh-contact-sync-apart-first");
    let mut second = device("mosh-contact-sync-apart-second");
    let links = [
        first.book.show("Аня").unwrap(),
        second.book.show("Аня").unwrap(),
    ];
    exchange(&mut first, &mut second);
    let kept = first.book.link().unwrap();
    assert_eq!(second.book.link().as_deref(), Some(kept.as_str()));
    assert!(links.contains(&kept));

    let reset = second.book.reset().unwrap();
    exchange(&mut first, &mut second);
    assert_eq!(first.book.link().as_deref(), Some(reset.as_str()));
    for link in links.iter().chain([&reset]) {
        let address = ContactLink::parse(link).unwrap().address_key;
        for device in [&first, &second] {
            assert!(device.book.owns(&address), "every past link stays own");
        }
    }
}

#[test]
fn a_reset_on_one_device_keeps_the_old_generation_only_for_its_requests() {
    let mut first = device("mosh-contact-sync-reset-first");
    let mut second = device("mosh-contact-sync-reset-second");
    first.book.show("Аня").unwrap();
    pull(&mut second, &first);
    let old = first.book.current_address().unwrap();
    first
        .book
        .save_incoming(request(1, &old, &[("Привет", 1)]))
        .unwrap();
    pull(&mut second, &first);

    second.book.reset().unwrap();
    exchange(&mut first, &mut second);
    let new = second.book.current_address().unwrap();
    assert_ne!(new, old);
    assert_eq!(first.book.current_address(), Some(new));
    for device in [&first, &second] {
        assert!(
            device.book.keys_for(&old).is_some(),
            "the pending request can still be answered"
        );
    }
    first.book.tombstone(&[1; 16], NOW).unwrap();
    first.book.remove_incoming(&[1; 16]).unwrap();
    exchange(&mut first, &mut second);
    second.book.remove_incoming(&[1; 16]).unwrap();
    for device in [&mut first, &mut second] {
        assert_eq!(device.book.hosted_generations().unwrap().len(), 1);
        assert!(device.book.keys_for(&old).is_none());
    }
}

#[test]
fn texts_unite_and_a_decision_on_one_device_settles_the_request_on_both() {
    let mut first = device("mosh-contact-sync-texts-first");
    let mut second = device("mosh-contact-sync-texts-second");
    first.book.show("Аня").unwrap();
    pull(&mut second, &first);
    let address = first.book.current_address().unwrap();
    first
        .book
        .save_incoming(request(1, &address, &[("раз", 1)]))
        .unwrap();
    second
        .book
        .save_incoming(request(1, &address, &[("два", 2)]))
        .unwrap();
    second
        .book
        .save_incoming(request(2, &address, &[("спам", 3)]))
        .unwrap();
    exchange(&mut first, &mut second);
    assert_eq!(bodies(&first, 1), ["раз", "два"]);
    assert_eq!(bodies(&second, 1), ["раз", "два"]);
    assert_eq!(bodies(&first, 2), ["спам"]);

    let stale = second.book.export_sync(None, NOW);
    first.book.tombstone(&[1; 16], NOW).unwrap();
    first.book.block("opener-2", None, NOW).unwrap();
    first.book.record_admitted(&[3; 16], "chat").unwrap();
    pull(&mut second, &first);
    for id in [1, 2] {
        let request = second.book.incoming_request(&[id; 16]).unwrap();
        assert!(second.book.settled(request, NOW), "request {id}");
    }
    assert!(second.book.admitted(&[3; 16]));
    first.book.remove_incoming(&[1; 16]).unwrap();
    first.book.merge_sync(stale, NOW).unwrap();
    assert!(
        first.book.incoming_request(&[1; 16]).is_none(),
        "a stale page does not bring a deleted request back"
    );
    assert!(
        first.book.deleted(&[1; 16], NOW + 29 * DAY_MS),
        "the tombstone lasts 30 days"
    );
}

#[test]
fn a_request_with_long_texts_travels_over_several_pages() {
    let mut first = device("mosh-contact-sync-long-first");
    let mut second = device("mosh-contact-sync-long-second");
    first.book.show("Аня").unwrap();
    let address = first.book.current_address().unwrap();
    let body = "\"цитата\"\n\u{1}".repeat(120);
    let texts: Vec<(String, u64)> = (0..10).map(|i| (format!("{i}{body}"), i)).collect();
    let texts: Vec<(&str, u64)> = texts.iter().map(|(b, t)| (b.as_str(), *t)).collect();
    first
        .book
        .save_incoming(request(1, &address, &texts))
        .unwrap();
    assert!(first.book.export_sync(None, NOW).next.is_some());
    exchange(&mut first, &mut second);
    assert_eq!(bodies(&second, 1), bodies(&first, 1));
    assert_eq!(bodies(&second, 1).len(), 10);
}

/// Texts made of characters JSON escapes six-fold still travel: a request
/// at its limits never makes a part too large for a page.
#[test]
fn a_request_of_escaped_texts_at_its_limits_travels() {
    let mut first = device("mosh-contact-sync-escaped-first");
    let mut second = device("mosh-contact-sync-escaped-second");
    first.book.show("Аня").unwrap();
    let address = first.book.current_address().unwrap();
    let mut escaped = request(1, &address, &[]);
    escaped.texts = (0..10)
        .map(|i| RequestText {
            message_id: format!("text-{i}"),
            body: "\u{1}".repeat(2_000),
            sent_at_ms: i,
        })
        .collect();
    first.book.save_incoming(escaped).unwrap();
    exchange(&mut first, &mut second);
    assert_eq!(bodies(&second, 1).len(), 10);
}

/// A sibling that stored past the intake limits (an older build, or a
/// forged page) does not carry this device past them.
#[test]
fn a_sibling_cannot_store_past_the_request_limits() {
    let mut first = device("mosh-contact-sync-limits-first");
    let mut second = device("mosh-contact-sync-limits-second");
    first.book.show("Аня").unwrap();
    pull(&mut second, &first);
    let address = first.book.current_address().unwrap();
    let long = "я".repeat(1_001);
    let mut texts: Vec<(String, u64)> = (0..12).map(|i| (format!("{i}"), i)).collect();
    texts.insert(0, (long, 0));
    let texts: Vec<(&str, u64)> = texts.iter().map(|(b, t)| (b.as_str(), *t)).collect();
    first
        .book
        .save_incoming(request(1, &address, &texts))
        .unwrap();
    for id in 2..=60 {
        first
            .book
            .save_incoming(request(id, &address, &[]))
            .unwrap();
    }

    pull(&mut second, &first);

    assert_eq!(second.book.incoming().count(), 50, "the pending cap holds");
    let kept = bodies(&second, 1);
    assert_eq!(kept.len(), 10, "ten texts per request");
    assert!(kept.iter().all(|body| body.len() <= 2_000));
}

#[test]
fn concurrent_accepts_keep_each_devices_own_invitation() {
    let mut first = device("mosh-contact-sync-accept-first");
    let mut second = device("mosh-contact-sync-accept-second");
    let mut third = device("mosh-contact-sync-accept-third");
    first.book.show("Аня").unwrap();
    let address = first.book.current_address().unwrap();
    first.book.save_incoming(request(1, &address, &[])).unwrap();
    pull(&mut second, &first);
    let accepted = |session: &str| Accepted {
        session_id: session.into(),
        invite_uri: format!("mosh://invite/{session}"),
    };
    first
        .book
        .record_accept(&[1; 16], accepted("first"))
        .unwrap();
    second
        .book
        .record_accept(&[1; 16], accepted("second"))
        .unwrap();
    pull(&mut first, &second);
    pull(&mut second, &first);
    pull(&mut third, &first);
    let own = |device: &Device| {
        device
            .book
            .incoming_request(&[1; 16])
            .unwrap()
            .accepted
            .clone()
    };
    assert_eq!(own(&first), Some(accepted("first")));
    assert_eq!(own(&second), Some(accepted("second")));
    assert_eq!(
        own(&third),
        Some(accepted("first")),
        "a device that did not accept takes a sibling's invitation"
    );
    assert_eq!(
        third
            .book
            .record_accept(&[1; 16], accepted("third"))
            .unwrap(),
        Some(accepted("first")),
        "an Accept learned from a sibling does not keep a second invitation"
    );
}

#[test]
fn adopting_another_account_discards_its_address_but_not_this_installations_rows() {
    let mut device = device("mosh-contact-sync-adopt");
    device.book.show("Аня").unwrap();
    let address = device.book.current_address().unwrap();
    device
        .book
        .save_incoming(request(1, &address, &[]))
        .unwrap();
    device.book.bind_account("account", 0).unwrap();
    assert!(device.book.link().is_some(), "the same account keeps it");

    device.book.bind_account("adopted", 1).unwrap();
    assert!(device.book.link().is_none());
    assert_eq!(device.book.incoming().count(), 0);
    assert!(device.book.awaits_siblings(NOW));
}

#[test]
fn a_linked_device_waits_for_its_siblings_before_creating_an_address() {
    let mut lone = device("mosh-contact-sync-lone");
    lone.book.bind_account("account", 0).unwrap();
    assert!(!lone.book.awaits_siblings(NOW), "no siblings, no wait");

    let mut linked = device("mosh-contact-sync-wait");
    assert!(linked.book.awaits_siblings(NOW));
    assert!(linked.book.awaits_siblings(NOW + 9_999));
    assert!(
        !linked.book.awaits_siblings(NOW + 10_000),
        "siblings offline"
    );

    let mut answered = device("mosh-contact-sync-answered");
    let empty = device("mosh-contact-sync-empty");
    assert!(answered.book.awaits_siblings(NOW));
    pull(&mut answered, &empty);
    assert!(
        !answered.book.awaits_siblings(NOW),
        "a sibling without an address answered"
    );
}
