//! The account an address belongs to and the wait for its linked devices.
use super::*;

#[test]
fn adopting_another_account_discards_its_address_but_not_this_installations_rows() {
    let mut device = device("mosh-contact-sync-adopt");
    device.book.show("Аня").unwrap();
    let address = device.book.address.current().unwrap();
    device
        .book
        .requests
        .save_incoming(request(1, &address, &[]))
        .unwrap();
    device
        .book
        .bind_account("account", &["here".to_string()])
        .unwrap();
    assert!(
        device.book.address.link().is_some(),
        "the same account keeps it"
    );

    device
        .book
        .bind_account("adopted", &["here".to_string(), "there".to_string()])
        .unwrap();
    assert!(device.book.address.link().is_none());
    assert_eq!(device.book.requests.incoming().count(), 0);
    assert!(device.book.awaits_siblings(NOW));
}

#[test]
fn a_linked_device_waits_for_its_siblings_before_creating_an_address() {
    let mut lone = device("mosh-contact-sync-lone");
    lone.book
        .bind_account("account", &["here".to_string()])
        .unwrap();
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
