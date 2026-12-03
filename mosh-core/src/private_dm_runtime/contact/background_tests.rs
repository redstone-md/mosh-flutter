//! A message request that reaches an owner while Mosh is off screen on
//! Android (MOSH-168): the background delivery queue holds one alert for
//! it that names no one and quotes nothing, as the app's own alert does.
use super::tests::{installation, open, requests, Installation};
use super::*;
use crate::persistence::BackgroundNotification;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

/// Steps both sides `rounds` times at `now`, so repeats due then are sent.
fn step(installations: &mut [&mut Installation], now: u64, rounds: usize) {
    for _ in 0..rounds {
        for installation in installations.iter_mut() {
            installation.runtime.drain_inbound_at(now);
        }
    }
}

/// Mosh leaves the screen with background waiting on.
fn leave_screen(owner: &Installation) {
    owner.store.save_background_intent(false, true).unwrap();
}

fn pending(owner: &Installation) -> Vec<BackgroundNotification> {
    owner.store.pending_background_notifications(16).unwrap()
}

/// An owner off screen, its address, and an opener whose acknowledgements
/// are lost, so it repeats its request and texts.
fn background_owner(dir: &TempDirectory, net: &Arc<MemoryNet>) -> (Installation, String) {
    let mut owner = installation(net, dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    leave_screen(&owner);
    net.refuse_publishes(&owner.peer, true);
    (owner, link)
}

#[test]
fn a_request_in_the_background_alerts_once_without_its_sender_or_texts() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-alert");
    let (mut owner, link) = background_owner(&dir, &net);
    let mut opener = installation(&net, &dir, 2);
    let request = open(&mut opener, &link, "Боря Секретов");
    opener
        .runtime
        .send_contact_request_text(&request, "Привет, это тайна".into())
        .unwrap();
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now, 3);

    let alerts = pending(&owner);
    assert_eq!(alerts.len(), 1, "one alert for the request");
    let alert = &alerts[0];
    assert!(alert.request);
    assert_eq!(
        (alert.sender.as_deref(), alert.text.as_deref()),
        (None, None)
    );
    assert_eq!(alert.message_count, 1);
    let shown = format!("{alert:?}");
    for private in ["Боря", "Секретов", "тайна", opener.peer.as_str()] {
        assert!(!shown.contains(private), "{private} reached the alert");
    }

    step(&mut [&mut owner, &mut opener], now + 2_500, 3);
    assert_eq!(pending(&owner)[0].revision, alert.revision, "a repeat");
    owner
        .store
        .ack_background_notification(&alert.id, alert.revision)
        .unwrap();
    opener
        .runtime
        .send_contact_request_text(&request, "Ты тут?".into())
        .unwrap();
    step(&mut [&mut owner, &mut opener], now + 10_000, 3);
    assert_eq!(requests(&mut owner)[0].messages.len(), 2);
    assert!(pending(&owner).is_empty(), "texts and repeats alert again");
}

#[test]
fn a_request_while_mosh_is_on_screen_is_left_to_the_app() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-on-screen");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    owner.store.save_background_intent(true, true).unwrap();
    open(&mut opener, &link, "Боря");
    step(&mut [&mut owner, &mut opener], now_ms(), 3);

    assert_eq!(requests(&mut owner).len(), 1);
    assert!(pending(&owner).is_empty());
}

#[test]
fn a_deleted_request_alerts_no_more_even_before_its_alert_is_shown() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-delete");
    let (mut owner, link) = background_owner(&dir, &net);
    let mut opener = installation(&net, &dir, 2);
    open(&mut opener, &link, "Боря");
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now, 3);
    assert_eq!(pending(&owner).len(), 1);

    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.delete_contact_request(&incoming).unwrap();
    assert!(pending(&owner).is_empty(), "the queued alert stays");
    step(&mut [&mut owner, &mut opener], now + 2_500, 3);
    assert!(pending(&owner).is_empty(), "a repeat alerted again");
}

#[test]
fn a_blocked_opener_alerts_no_more_even_with_a_new_request() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-block");
    let (mut owner, link) = background_owner(&dir, &net);
    let mut opener = installation(&net, &dir, 2);
    let request = open(&mut opener, &link, "Боря");
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now, 3);
    assert_eq!(pending(&owner).len(), 1);

    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.block_contact_request(&incoming).unwrap();
    assert!(pending(&owner).is_empty(), "the queued alert stays");
    opener.runtime.delete_contact_request(&request).unwrap();
    open(&mut opener, &link, "Боря");
    step(&mut [&mut owner, &mut opener], now + 2_500, 3);
    assert!(pending(&owner).is_empty(), "the new request alerted");
}

#[test]
fn an_accepted_request_alerts_no_more_even_before_its_alert_is_shown() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-accept");
    let (mut owner, link) = background_owner(&dir, &net);
    let mut opener = installation(&net, &dir, 2);
    open(&mut opener, &link, "Боря");
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now, 3);
    assert_eq!(pending(&owner).len(), 1);

    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    assert!(pending(&owner).is_empty(), "the queued alert stays");
}

#[test]
fn a_withdrawn_request_alerts_no_more_even_before_its_alert_is_shown() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-background-withdraw");
    let (mut owner, link) = background_owner(&dir, &net);
    let mut opener = installation(&net, &dir, 2);
    let request = open(&mut opener, &link, "Боря");
    let now = now_ms();
    step(&mut [&mut owner, &mut opener], now, 3);
    assert_eq!(pending(&owner).len(), 1);

    opener.runtime.delete_contact_request(&request).unwrap();
    step(&mut [&mut owner, &mut opener], now, 3);
    assert!(requests(&mut owner).is_empty());
    assert!(pending(&owner).is_empty(), "the queued alert stays");
}
