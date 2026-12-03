use super::*;
use crate::contact_address::link::ContactLink;
use crate::contact_address::WakeRotation;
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

// The new address and the rotation of the one it replaced are one write, so
// a saved address never leaves the old link's phones without a rotation.
#[test]
fn a_reset_whose_rotation_cannot_be_saved_keeps_the_address() {
    let directory = TempDirectory::new("mosh-contact-reset-rotation-unsaved");
    let rows = store(&directory);
    let mut book = AddressBook::open(rows.clone()).unwrap();
    let link = book.show("Аня").unwrap();
    let fault = rows.refuse_contact_address_keys("wake-rotate:");
    assert!(book.reset().is_err());
    drop(fault);
    assert_eq!(book.address.link().as_deref(), Some(link.as_str()));
    assert!(book.address.wake_rotations().is_empty());
    drop((book, rows));
    let reopened = AddressBook::open(store(&directory)).unwrap();
    assert_eq!(reopened.address.link(), Some(link));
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

// Merges rank addresses so a replaced one should not return, but a merge
// that brought one back must never have its request handle retired: the
// handle of the address it replaced is rotated onto it instead.
#[test]
fn an_address_a_merge_brings_back_keeps_its_request_wake_handle() {
    let directory = TempDirectory::new("mosh-contact-wake-restored");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    book.show("Аня").unwrap();
    let restored = book.address.state.clone().unwrap();
    let first = book.address.wake_secret().unwrap();
    book.address.reset(|_| false).unwrap();
    let second = book.address.wake_secret().unwrap();
    let rotation = |from: &str, to: &str| WakeRotation {
        from: from.to_string(),
        to: to.to_string(),
    };
    assert_eq!(book.address.wake_rotations(), [rotation(&first, &second)]);

    book.address.replace(restored, |_| false).unwrap();

    assert_eq!(book.address.wake_rotations(), [rotation(&second, &first)]);
    drop(book);
    let reopened = AddressBook::open(store(&directory)).unwrap();
    assert_eq!(
        reopened.address.wake_rotations(),
        [rotation(&second, &first)]
    );
}

// A device that restarted sends no rotation before its linked devices'
// address state has merged in, as that merge may bring the address back;
// linked devices that stay closed hold it up for 10 s only.
#[test]
fn rotations_wait_a_while_for_a_linked_device_to_answer() {
    let directory = TempDirectory::new("mosh-contact-wake-siblings");
    let mut book = AddressBook::open(store(&directory)).unwrap();
    book.bind_account("account", 1).unwrap();
    book.show("Аня").unwrap();
    book.address.reset(|_| false).unwrap();
    let start = 1_000_000;

    assert!(book.wake_rotations(start).is_empty());
    assert!(book.wake_rotations(start + 9_999).is_empty());
    assert_eq!(
        book.wake_rotations(start + 10_000).len(),
        1,
        "none answered"
    );

    drop(book);
    let mut answered = AddressBook::open(store(&directory)).unwrap();
    answered.bind_account("account", 1).unwrap();
    answered.heard_from_sibling();
    assert_eq!(answered.wake_rotations(start).len(), 1);
}
