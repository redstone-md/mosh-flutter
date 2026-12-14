use super::*;
use crate::contact_address::frames::RequestIntro;
use crate::contact_address::link::ContactLink;
use crate::contact_address::records::{OutgoingRequest, Withdrawal};
use crate::contact_address::tests::open_book;
use crate::contact_address::WakeRotation;
use crate::test_temp_directory::TempDirectory;

fn store(directory: &TempDirectory) -> Arc<Persistence> {
    Arc::new(Persistence::open_with_dek(&directory.path().join("history"), [5; 32]).unwrap())
}

#[test]
fn the_address_is_created_on_first_show_and_survives_reopening() {
    let directory = TempDirectory::new("mosh-contact-book");
    let mut book = open_book(store(&directory)).unwrap();
    assert!(book.address.link().is_none());
    let link = book.show("Аня").unwrap();
    assert_eq!(book.show("Аня").unwrap(), link);
    drop(book);
    let mut reopened = open_book(store(&directory)).unwrap();
    assert_eq!(reopened.address.link().as_deref(), Some(link.as_str()));
    assert_eq!(reopened.show("Аня").unwrap(), link);
}

#[test]
fn a_rename_re_signs_the_link_with_the_same_keys() {
    let directory = TempDirectory::new("mosh-contact-rename");
    let mut book = open_book(store(&directory)).unwrap();
    let before = ContactLink::parse(&book.show("Аня").unwrap()).unwrap();
    let after = ContactLink::parse(&book.show("Анна").unwrap()).unwrap();
    assert_eq!(after.name, "Анна");
    assert_eq!(after.address_key, before.address_key);
    assert_eq!(after.hosts, before.hosts);
    drop(book);
    let reopened = open_book(store(&directory)).unwrap();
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
    let mut book = open_book(store(&directory)).unwrap();
    assert!(
        book.reset().is_err(),
        "nothing to reset before the first show"
    );
    let before = ContactLink::parse(&book.show("Аня").unwrap()).unwrap();
    let after = ContactLink::parse(&book.reset().unwrap()).unwrap();
    assert_eq!(after.name, "Аня");
    assert_ne!(after.address_key, before.address_key);
    assert_ne!(after.hosts, before.hosts);
    drop(book);
    let mut reopened = open_book(store(&directory)).unwrap();
    assert_eq!(
        ContactLink::parse(&reopened.show("Аня").unwrap())
            .unwrap()
            .address_key,
        after.address_key
    );
}

// A removed device keeps the address secret, so links already shared reach
// its onion until a reset; the reset's link names nothing it can host and
// seals to keys it does not hold (ADR 0056). The revoke flow offers it only
// when there is an address to reset.
#[test]
fn a_reset_after_a_removal_leaves_the_removed_device_nothing_to_host() {
    let directory = TempDirectory::new("mosh-contact-reset-removed");
    let mut book = open_book(store(&directory)).unwrap();
    let both = ["here".to_string(), "removed".to_string()];
    book.bind_account("account", &both).unwrap();
    assert!(!book.exists(), "nothing to offer a reset of");
    let shared = ContactLink::parse(&book.show("Аня").unwrap()).unwrap();
    assert!(book.exists());
    book.bind_account("account", &both[..1]).unwrap();
    let kept = ContactLink::parse(&book.address.link().unwrap()).unwrap();
    let removed_hosts: Vec<_> = shared
        .hosts
        .iter()
        .filter(|host| !kept.hosts.contains(host))
        .collect();
    assert_eq!(removed_hosts.len(), 1, "the shared link names its onion");

    let reset = ContactLink::parse(&book.reset().unwrap()).unwrap();

    assert!(!reset.hosts.iter().any(|host| removed_hosts.contains(&host)));
    assert_ne!(reset.seal_key, shared.seal_key);
    assert_ne!(reset.address_key, shared.address_key);
}

#[test]
fn a_reset_that_cannot_be_saved_keeps_the_address() {
    let directory = TempDirectory::new("mosh-contact-reset-unsaved");
    let store = store(&directory);
    let mut book = open_book(store.clone()).unwrap();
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
    let mut book = open_book(rows.clone()).unwrap();
    let link = book.show("Аня").unwrap();
    let fault = rows.refuse_contact_address_keys("wake-rotate:");
    assert!(book.reset().is_err());
    drop(fault);
    assert_eq!(book.address.link().as_deref(), Some(link.as_str()));
    assert!(book.address.wake_rotations().is_empty());
    drop((book, rows));
    let reopened = open_book(store(&directory)).unwrap();
    assert_eq!(reopened.address.link(), Some(link));
}

#[test]
fn a_binding_that_cannot_be_saved_binds_no_account() {
    let directory = TempDirectory::new("mosh-contact-bind-unsaved");
    let store = store(&directory);
    let mut book = open_book(store.clone()).unwrap();
    let link = book.show("Аня").unwrap();
    let fault = store.refuse_contact_address_writes();
    assert!(book.bind_account("first", &["here".to_string()]).is_err());
    drop(fault);
    book.bind_account("second", &["here".to_string()]).unwrap();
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
    let a = open_book(store(&first)).unwrap().show("Аня").unwrap();
    let b = open_book(store(&second)).unwrap().show("Аня").unwrap();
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
    let mut book = open_book(store(&directory)).unwrap();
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
    let reopened = open_book(store(&directory)).unwrap();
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
    let mut book = open_book(store(&directory)).unwrap();
    book.bind_account("account", &["here".to_string(), "there".to_string()])
        .unwrap();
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
    let mut answered = open_book(store(&directory)).unwrap();
    answered
        .bind_account("account", &["here".to_string(), "there".to_string()])
        .unwrap();
    answered.heard_from_sibling();
    assert_eq!(answered.wake_rotations(start).len(), 1);
}

/// A sibling that has yet to learn of a withdrawal does not hand over the
/// Accept it cancelled, which a newer request had taken over.
#[test]
fn a_merged_request_comes_without_an_accept_a_withdrawal_cancelled() {
    const NOW: u64 = 1_000_000;
    let directory = TempDirectory::new("mosh-contact-merge-cancelled");
    let mut book = open_book(store(&directory)).unwrap();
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
            met: None,
        },
        texts: Vec::new(),
        received_ms: NOW,
        accepted: Some(accepted),
        address: book.address.current().unwrap(),
    };
    let merged = book.merge_incoming(remote, NOW).unwrap().unwrap();
    assert_eq!(merged.accepted, None);
}

/// A withdrawal that cannot be saved whole keeps the request it would have
/// replaced, never both: a request left beside its withdrawal would be sent
/// again once the withdrawal expires.
fn outgoing(link: String) -> OutgoingRequest {
    OutgoingRequest {
        link,
        intro: RequestIntro {
            request_id: [3; 16],
            opener: "opener".into(),
            name: "Боря".into(),
            reply_key: [1; 32],
            request_key: [2; 32],
            proof: Vec::new(),
            met: None,
        },
        reply_private: Vec::new(),
        request_seed: [4; 32],
        texts: Vec::new(),
        acked: Default::default(),
        created_ms: 0,
        chat: None,
        owner_wakes: Default::default(),
        in_person: false,
        meeting_nonce: None,
        join: None,
    }
}

#[test]
fn a_withdrawal_that_cannot_be_saved_keeps_only_the_request() {
    let directory = TempDirectory::new("mosh-contact-withdraw-unsaved");
    let store = store(&directory);
    let mut book = open_book(store.clone()).unwrap();
    let request = outgoing(book.show("Аня").unwrap());
    let address_key = request.address().address_key;
    book.sent.save_outgoing(request.clone()).unwrap();
    let fault = store.refuse_background_delivery_writes();
    assert!(book.sent.withdraw(request, 0).is_err());
    drop(fault);
    let reopened = open_book(store).unwrap();
    assert!(reopened.sent.outgoing_to(&address_key).is_some());
    assert_eq!(reopened.sent.withdrawals().count(), 0);
}

/// A request saved under a link format this version no longer reads (the
/// version 1 links before MOSH-178) is dropped on open, not a panic later.
#[test]
fn a_saved_request_whose_link_no_longer_reads_is_dropped() {
    let directory = TempDirectory::new("mosh-contact-stale-link");
    let store = store(&directory);
    let mut book = open_book(store.clone()).unwrap();
    let request = outgoing(book.show("Аня").unwrap());
    let address = hex::encode(request.address().address_key);
    let stale = OutgoingRequest {
        link: "mosh:contact/unsupported".into(),
        ..request.clone()
    };
    store
        .put_contact_address_row(
            &format!("out:{address}"),
            &serde_json::to_vec(&stale).unwrap(),
        )
        .unwrap();
    let withdrawn = Withdrawal::new(stale, 0);
    store
        .put_contact_address_row("withdrawn:0303", &serde_json::to_vec(&withdrawn).unwrap())
        .unwrap();

    let reopened = open_book(store.clone()).unwrap();
    assert_eq!(reopened.sent.outgoing().count(), 0);
    assert_eq!(reopened.sent.withdrawals().count(), 0);
    let keys: Vec<String> = store
        .contact_address_rows()
        .unwrap()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert!(!keys
        .iter()
        .any(|key| key.starts_with("out:") || key.starts_with("withdrawn:")));
}
