//! Waking the owner's phones for a message request (ADR 0056, "Waking an
//! owner phone") between independent runtimes on the memory network.
use super::super::tests::temp_store;
use super::linked_tests::sync;
use super::tests::{installation, open, requests, restart, restarted, Installation};
use super::*;
use crate::contact_address::{request_handle, ContactLink, WakeRotation};
use crate::conversation::wake::tests::SERVICE;
use crate::conversation::wake::{Wake, WakePurpose, WakeSetup};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

fn step(installations: &mut [&mut Installation], now: u64) {
    for _ in 0..3 {
        for installation in installations.iter_mut() {
            installation.runtime.drain_inbound_at(now);
        }
    }
}

/// The request wakes `opener` asked for since the last take.
fn request_wakes(opener: &mut Installation) -> Vec<Wake> {
    opener
        .runtime
        .take_wake_requests()
        .into_iter()
        .filter(|wake| matches!(wake.purpose, WakePurpose::Request { .. }))
        .collect()
}

/// The request handle `link` carries, as a wake names it.
fn handle_in(link: &str) -> String {
    URL_SAFE_NO_PAD.encode(ContactLink::parse(link).unwrap().wake_handle.unwrap())
}

/// An owner whose Mosh was closed after it showed its address, and an
/// opener in a build with a wake service that opened the link.
struct Closed {
    net: Arc<MemoryNet>,
    _dir: TempDirectory,
    owner_store: Arc<Persistence>,
    opener: Installation,
    link: String,
    request: String,
}

fn closed_owner(name: &str, background: bool) -> Closed {
    let net = MemoryNet::new();
    let dir = TempDirectory::new(name);
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    owner
        .store
        .save_background_intent(!background, true)
        .unwrap();
    net.take_offline(&owner.peer);
    let mut opener = installation(&net, &dir, 2);
    opener.runtime.set_wake(WakeSetup::waking_through(SERVICE));
    let request = open(&mut opener, &link, "Боря");
    Closed {
        net,
        _dir: dir,
        owner_store: owner.store.clone(),
        opener,
        link,
        request,
    }
}

#[test]
fn an_unanswered_request_wakes_the_owner_phones_on_a_backoff_and_names_nothing_else() {
    let Closed {
        mut opener,
        link,
        request,
        ..
    } = closed_owner("mosh-request-wake-backoff", true);
    let start = now_ms();
    step(&mut [&mut opener], start);
    assert!(
        request_wakes(&mut opener).is_empty(),
        "an online owner answers first"
    );

    let expected = Wake {
        service: SERVICE.to_string(),
        handle: handle_in(&link),
        purpose: WakePurpose::Request {
            request_id: request,
        },
    };
    let mut woken_at = Vec::new();
    for second in 1..=(15 + 120 + 240 + 1) {
        let now = start + second * 1_000;
        step(&mut [&mut opener], now);
        let wakes = request_wakes(&mut opener);
        assert!(wakes.iter().all(|wake| *wake == expected), "{wakes:?}");
        woken_at.extend(wakes.iter().map(|_| second));
    }
    assert_eq!(woken_at, [15, 135, 375], "15 s, then 2 and 4 minutes later");
}

// A restart must not wake the owner's phones 15 s after every launch.
#[test]
fn a_restarted_opener_keeps_its_wake_backoff() {
    let Closed {
        net, mut opener, ..
    } = closed_owner("mosh-request-wake-restart", true);
    let start = now_ms();
    let mut woken_at = Vec::new();
    for second in 0..=200 {
        step(&mut [&mut opener], start + second * 1_000);
        woken_at.extend(request_wakes(&mut opener).iter().map(|_| second));
    }
    assert_eq!(woken_at, [15, 135]);

    let mut opener = restarted(&net, opener);
    opener.runtime.set_wake(WakeSetup::waking_through(SERVICE));
    for second in 201..=400 {
        step(&mut [&mut opener], start + second * 1_000);
        woken_at.extend(request_wakes(&mut opener).iter().map(|_| second));
    }
    assert_eq!(woken_at, [15, 135, 375], "the 4 minutes run on");
}

#[test]
fn an_acknowledged_request_a_build_without_a_service_and_an_old_link_wake_no_one() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-request-wake-none");
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let old_link = owner.runtime.contact_link_without_wake();
    let mut answered = installation(&net, &dir, 2);
    let mut no_service = installation(&net, &dir, 3);
    let mut old = installation(&net, &dir, 4);
    for opener in [&mut answered, &mut old] {
        opener.runtime.set_wake(WakeSetup::waking_through(SERVICE));
    }
    open(&mut answered, &link, "Боря");
    let start = now_ms();
    step(&mut [&mut owner, &mut answered], start);
    assert_eq!(requests(&mut owner).len(), 1);
    net.take_offline(&owner.peer);
    open(&mut no_service, &link, "Вера");
    open(&mut old, &old_link, "Гоша");

    for minutes in [1, 10, 60] {
        let now = start + minutes * 60_000;
        step(&mut [&mut answered, &mut no_service, &mut old], now);
        for opener in [&mut answered, &mut no_service, &mut old] {
            assert!(request_wakes(opener).is_empty(), "after {minutes} min");
        }
    }
    assert_eq!(
        requests(&mut old)[0].name,
        "Аня",
        "the old link still opens"
    );
}

// The woken phone hosts the address for a while: the opener sends its
// frames again at once after a wake, not at the end of a minute's gap.
#[test]
fn a_woken_owner_takes_the_request_in_within_seconds_and_alerts_once() {
    let Closed {
        net,
        owner_store,
        mut opener,
        ..
    } = closed_owner("mosh-request-wake-woken", true);
    let start = now_ms();
    for second in 0..=135 {
        step(&mut [&mut opener], start + second * 1_000);
    }
    assert_eq!(
        request_wakes(&mut opener).len(),
        2,
        "the second wake is out"
    );

    // Frames went out at the wake and 2 s later; the next is due 6 s after
    // it, where without the wake it would be a minute away.
    let mut owner = restart(&net, 1, owner_store);
    let woken = start + 138_000;
    step(&mut [&mut owner], woken);
    step(&mut [&mut opener, &mut owner], start + 141_000);

    assert_eq!(requests(&mut owner).len(), 1, "the request is stored");
    let alerts = owner.store.pending_background_notifications(16).unwrap();
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].request);
    step(&mut [&mut opener, &mut owner], woken + 30_000);
    let later = owner.store.pending_background_notifications(16).unwrap();
    assert_eq!(
        later
            .iter()
            .map(|alert| (&alert.id, alert.revision))
            .collect::<Vec<_>>(),
        [(&alerts[0].id, alerts[0].revision)],
        "repeats alert no more"
    );
    step(&mut [&mut opener], woken + 600_000);
    assert!(request_wakes(&mut opener).is_empty(), "acknowledged");
}

// A runtime whose address book cannot open must not read as "no address":
// the phone would take that as nothing to join.
#[test]
fn a_runtime_without_its_address_book_cannot_say_the_request_wake_secret() {
    let net = MemoryNet::new();
    let mut runtime = PrivateDmRuntime::with_transport(net.endpoint("a"), temp_store(), None);

    assert!(runtime.contact_request_wake_secret().is_err());
    assert!(runtime.contact_wake_rotations().is_err());
}

// Every phone of the account joins the one handle the link carries.
#[test]
fn linked_devices_share_the_request_wake_of_the_address() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-request-wake-linked");
    let mut first = installation(&net, &dir, 1);
    let mut second = installation(&net, &dir, 2);
    assert_eq!(
        second.runtime.contact_request_wake_secret().unwrap(),
        None,
        "no address yet"
    );
    let link = first.runtime.ensure_contact_address("Аня").unwrap();
    sync(&first, &second);

    let secret = first
        .runtime
        .contact_request_wake_secret()
        .unwrap()
        .unwrap();
    assert_eq!(
        second.runtime.contact_request_wake_secret().unwrap(),
        Some(secret.clone())
    );
    assert_eq!(
        URL_SAFE_NO_PAD.encode(request_handle(&secret)),
        handle_in(&link)
    );
    assert!(!link.contains(&secret));
}

// A reset rotates the old handle onto the new one at the wake service, so
// the old link wakes no phone and closed phones move to the new link; the
// linked device that learns of the reset sends it too, in case the
// resetting one has no service.
#[test]
fn a_reset_rotates_the_old_request_handle_onto_the_new_one() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-request-wake-reset");
    let mut first = installation(&net, &dir, 1);
    let mut second = installation(&net, &dir, 2);
    let old_link = first.runtime.ensure_contact_address("Аня").unwrap();
    sync(&first, &second);
    let old = first
        .runtime
        .contact_request_wake_secret()
        .unwrap()
        .unwrap();
    assert!(first.runtime.contact_wake_rotations().unwrap().is_empty());

    let new_link = first.runtime.reset_contact_address().unwrap();
    sync(&first, &second);

    let new = first
        .runtime
        .contact_request_wake_secret()
        .unwrap()
        .unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(request_handle(&new)),
        handle_in(&new_link)
    );
    assert_eq!(
        URL_SAFE_NO_PAD.encode(request_handle(&old)),
        handle_in(&old_link)
    );
    let rotation = WakeRotation {
        from: old.clone(),
        to: new.clone(),
    };
    for device in [&mut first, &mut second] {
        assert_eq!(
            device.runtime.contact_request_wake_secret().unwrap(),
            Some(new.clone())
        );
        assert_eq!(
            device.runtime.contact_wake_rotations().unwrap(),
            std::slice::from_ref(&rotation)
        );
    }

    // Kept until the service took it, across a restart.
    let mut first = restarted(&net, first);
    assert_eq!(first.runtime.contact_wake_rotations().unwrap(), [rotation]);
    first.runtime.contact_wake_rotated(&old).unwrap();
    assert!(first.runtime.contact_wake_rotations().unwrap().is_empty());
    let mut first = restarted(&net, first);
    assert!(first.runtime.contact_wake_rotations().unwrap().is_empty());
}
