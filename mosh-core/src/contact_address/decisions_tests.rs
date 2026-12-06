use crate::contact_address::tests::open_book;
use crate::contact_address::AddressBook;
use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;
use std::sync::Arc;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn reopen(directory: &TempDirectory) -> AddressBook {
    let store = Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap();
    open_book(Arc::new(store)).unwrap()
}

#[test]
fn a_tombstone_refuses_its_request_for_30_days_and_is_then_dropped() {
    let directory = TempDirectory::new("mosh-contact-tombstones");
    let mut book = reopen(&directory);
    book.decisions.tombstone(&[1; 16], 0).unwrap();
    drop(book);
    let mut book = reopen(&directory);
    assert!(book.decisions.deleted(&[1; 16], 29 * DAY_MS));
    assert!(!book.decisions.deleted(&[1; 16], 30 * DAY_MS));
    assert!(!book.decisions.deleted(&[2; 16], 0));

    book.decisions.tombstone(&[2; 16], 31 * DAY_MS).unwrap();
    drop(book);
    let book = reopen(&directory);
    assert!(
        !book.decisions.deleted(&[1; 16], 0),
        "the expired row is gone"
    );
    assert!(book.decisions.deleted(&[2; 16], 31 * DAY_MS));
}

#[test]
fn the_blocklist_keeps_the_newest_1000_openers() {
    let directory = TempDirectory::new("mosh-contact-blocklist");
    let mut book = reopen(&directory);
    for index in 0..=1000u64 {
        book.decisions
            .block(&format!("peer-{index}").into(), None, index)
            .unwrap();
    }
    book.decisions
        .block(&"chat-peer".into(), Some("signer".into()), 2_000)
        .unwrap();
    drop(book);
    let book = reopen(&directory);
    assert!(!book.decisions.blocks(&"peer-0".into()));
    assert!(!book.decisions.blocks(&"peer-1".into()));
    assert!(book.decisions.blocks(&"peer-2".into()));
    assert!(book.decisions.blocks(&"peer-1000".into()));
    assert!(book.decisions.blocks(&"chat-peer".into()));
    assert_eq!(
        book.decisions.blocked_signers().collect::<Vec<_>>(),
        ["signer"]
    );
}

#[test]
fn an_opener_blocked_from_two_chats_lists_both_signers() {
    let directory = TempDirectory::new("mosh-contact-blocked-twice");
    let mut book = reopen(&directory);
    book.decisions
        .block(&"opener".into(), Some("first-chat".into()), 1)
        .unwrap();
    book.decisions
        .block(&"opener".into(), Some("second-chat".into()), 2)
        .unwrap();
    drop(book);
    let book = reopen(&directory);
    assert_eq!(
        book.decisions.blocked_signers().collect::<Vec<_>>(),
        ["first-chat", "second-chat"]
    );
}

#[test]
fn a_block_saved_with_one_signer_keeps_it() {
    let directory = TempDirectory::new("mosh-contact-blocked-legacy");
    let store = Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap();
    store
        .put_contact_address_row("block:opener", br#"{"blocked_ms":1,"mls_signer":"chat"}"#)
        .unwrap();
    drop(store);
    let book = reopen(&directory);
    assert_eq!(
        book.decisions.blocked_signers().collect::<Vec<_>>(),
        ["chat"]
    );
}

#[test]
fn a_replaced_request_is_refused_for_a_day_and_the_later_expiry_wins() {
    let directory = TempDirectory::new("mosh-contact-replaced-tombstone");
    let mut book = reopen(&directory);
    book.decisions.tombstone_replaced(&[1; 16], 0).unwrap();
    assert!(book.decisions.deleted(&[1; 16], DAY_MS - 1));
    assert!(!book.decisions.deleted(&[1; 16], DAY_MS));

    book.decisions.tombstone(&[2; 16], 0).unwrap();
    book.decisions.tombstone_replaced(&[2; 16], DAY_MS).unwrap();
    drop(book);
    let book = reopen(&directory);
    assert!(
        book.decisions.deleted(&[2; 16], 29 * DAY_MS),
        "a deletion outlasts a later replacement"
    );
}
