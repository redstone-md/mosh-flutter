use super::*;
use crate::contact_address::frames::RequestIntro;
use crate::contact_address::link::ContactLink;
use crate::test_temp_directory::TempDirectory;

fn store(directory: &TempDirectory) -> Arc<Persistence> {
    Arc::new(Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap())
}

#[test]
fn the_address_is_created_on_first_show_and_survives_reopening() {
    let directory = TempDirectory::new("mosh-contact-book");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    assert!(book.address.link().is_none());
    let link = book.show("Аня").unwrap();
    assert_eq!(book.show("Аня").unwrap(), link);
    drop(book);
    let mut reopened = AddressBook::open(store(&directory)).unwrap();
    assert_eq!(reopened.address.link().as_deref(), Some(link.as_str()));
    assert_eq!(reopened.show("Аня").unwrap(), link);
}

#[test]
fn a_rename_re_signs_the_link_with_the_same_keys() {
    let directory = TempDirectory::new("mosh-contact-rename");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    let before = ContactLink::parse(&book.show("Аня").unwrap()).unwrap();
    let after = ContactLink::parse(&book.show("Анна").unwrap()).unwrap();
    assert_eq!(after.name, "Анна");
    assert_eq!(after.address_key, before.address_key);
    assert_eq!(after.host_key, before.host_key);
    drop(book);
    let reopened = AddressBook::open(store(&directory)).unwrap();
    assert_eq!(
        ContactLink::parse(&reopened.address.link().unwrap())
            .unwrap()
            .name,
        "Анна"
    );
}

#[test]
fn a_reset_keeps_the_name_under_new_keys_and_survives_reopening() {
    let directory = TempDirectory::new("mosh-contact-reset-book");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    assert!(
        book.reset().is_err(),
        "nothing to reset before the first show"
    );
    let before = ContactLink::parse(&book.show("Аня").unwrap()).unwrap();
    let after = ContactLink::parse(&book.reset().unwrap()).unwrap();
    assert_eq!(after.name, "Аня");
    assert_ne!(after.address_key, before.address_key);
    assert_ne!(after.host_key, before.host_key);
    drop(book);
    let mut reopened = AddressBook::open(store(&directory)).unwrap();
    assert_eq!(
        ContactLink::parse(&reopened.show("Аня").unwrap())
            .unwrap()
            .address_key,
        after.address_key
    );
}

#[test]
fn a_reset_that_cannot_be_saved_keeps_the_address() {
    let directory = TempDirectory::new("mosh-contact-reset-unsaved");
    let store = store(&directory);
    let mut book = AddressBook::open(store.clone()).unwrap();
    let link = book.show("Аня").unwrap();
    let fault = store.refuse_contact_address_writes();
    assert!(book.reset().is_err());
    drop(fault);
    assert_eq!(book.address.link(), Some(link));
}

#[test]
fn a_binding_that_cannot_be_saved_binds_no_account() {
    let directory = TempDirectory::new("mosh-contact-bind-unsaved");
    let store = store(&directory);
    let mut book = AddressBook::open(store.clone()).unwrap();
    let link = book.show("Аня").unwrap();
    let fault = store.refuse_contact_address_writes();
    assert!(book.bind_account("first", 0).is_err());
    drop(fault);
    book.bind_account("second", 0).unwrap();
    assert_eq!(
        book.address.link(),
        Some(link),
        "an address storage holds unbound is not another account's"
    );
}

#[test]
fn two_installations_get_different_addresses() {
    let first = TempDirectory::new("mosh-contact-first");
    let second = TempDirectory::new("mosh-contact-second");
    let a = AddressBook::open(store(&first))
        .unwrap()
        .show("Аня")
        .unwrap();
    let b = AddressBook::open(store(&second))
        .unwrap()
        .show("Аня")
        .unwrap();
    assert_ne!(
        ContactLink::parse(&a).unwrap().address_key,
        ContactLink::parse(&b).unwrap().address_key
    );
}

/// A sibling that has yet to learn of a withdrawal does not hand over the
/// Accept it cancelled, which a newer request had taken over.
#[test]
fn a_merged_request_comes_without_an_accept_a_withdrawal_cancelled() {
    const NOW: u64 = 1_000_000;
    let directory = TempDirectory::new("mosh-contact-merge-cancelled");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    book.show("Аня").unwrap();
    book.decisions.tombstone(&[1; 16], NOW).unwrap();
    let accepted = Accepted {
        session_id: "minted".into(),
        invite_uri: "mosh://invite/minted".into(),
        held_by: vec![[1; 16], [2; 16]],
    };
    let remote = IncomingRequest {
        intro: RequestIntro {
            request_id: [2; 16],
            opener: "opener".into(),
            name: "Боря".into(),
            reply_key: [1; 32],
            request_key: [2; 32],
            proof: Vec::new(),
        },
        texts: Vec::new(),
        received_ms: NOW,
        accepted: Some(accepted),
        address: book.address.current().unwrap(),
    };
    let merged = book.merge_incoming(remote, NOW).unwrap().unwrap();
    assert_eq!(merged.accepted, None);
}
