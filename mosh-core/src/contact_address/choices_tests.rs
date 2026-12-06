use crate::contact_address::tests::sync_books;
use crate::contact_address::{lock, shared_book};
use crate::persistence::Persistence;
use crate::test_temp_directory::TempDirectory;
use std::sync::Arc;

/// The stores of two linked devices.
fn devices(name: &str) -> (TempDirectory, Arc<Persistence>, Arc<Persistence>) {
    let directory = TempDirectory::new(name);
    let open = |device: &str| {
        Arc::new(Persistence::open_with_dek(&directory.path().join(device), [5; 32]).unwrap())
    };
    let (phone, laptop) = (open("phone"), open("laptop"));
    (directory, phone, laptop)
}

#[test]
fn a_trust_choice_on_one_device_holds_on_the_other_after_a_sync() {
    let (_directory, phone, laptop) = devices("mosh-choices-sync");
    lock(&shared_book(&phone).unwrap())
        .choices
        .choose_trust("chat", true, 1_000)
        .unwrap();
    sync_books(&phone, &laptop);
    let laptop_book = shared_book(&laptop).unwrap();
    assert_eq!(lock(&laptop_book).choices.trusted("chat"), Some(true));
    lock(&laptop_book)
        .choices
        .choose_trust("chat", false, 2_000)
        .unwrap();
    sync_books(&phone, &laptop);
    let phone_book = shared_book(&phone).unwrap();
    assert_eq!(lock(&phone_book).choices.trusted("chat"), Some(false));
}

#[test]
fn choices_made_at_the_same_moment_settle_on_the_anonymous_one() {
    let (_directory, phone, laptop) = devices("mosh-choices-race");
    lock(&shared_book(&phone).unwrap())
        .choices
        .choose_trust("chat", true, 5_000)
        .unwrap();
    lock(&shared_book(&laptop).unwrap())
        .choices
        .choose_trust("chat", false, 5_000)
        .unwrap();
    lock(&shared_book(&phone).unwrap())
        .choices
        .choose_always_anonymous(false, 5_000)
        .unwrap();
    lock(&shared_book(&laptop).unwrap())
        .choices
        .choose_always_anonymous(true, 5_000)
        .unwrap();
    sync_books(&phone, &laptop);
    for store in [&phone, &laptop] {
        let book = shared_book(store).unwrap();
        assert_eq!(lock(&book).choices.trusted("chat"), Some(false));
        assert_eq!(lock(&book).choices.always_anonymous(), Some(true));
    }
}

#[test]
fn choices_survive_reopening_the_book() {
    let (directory, phone, _) = devices("mosh-choices-reopen");
    {
        let book = shared_book(&phone).unwrap();
        let mut book = lock(&book);
        book.choices.choose_trust("chat", true, 1_000).unwrap();
        book.choices.choose_always_anonymous(true, 1_000).unwrap();
    }
    drop(phone);
    let reopened =
        Arc::new(Persistence::open_with_dek(&directory.path().join("phone"), [5; 32]).unwrap());
    let book = crate::contact_address::AddressBook::open(reopened).unwrap();
    assert_eq!(book.choices.trusted("chat"), Some(true));
    assert_eq!(book.choices.always_anonymous(), Some(true));
}

#[test]
fn a_later_choice_wins_even_when_its_clock_runs_behind() {
    let (_directory, phone, _) = devices("mosh-choices-clock");
    let book = shared_book(&phone).unwrap();
    let mut book = lock(&book);
    book.choices.choose_always_anonymous(true, 9_000).unwrap();
    book.choices.choose_always_anonymous(false, 1_000).unwrap();
    assert_eq!(book.choices.always_anonymous(), Some(false));
}
