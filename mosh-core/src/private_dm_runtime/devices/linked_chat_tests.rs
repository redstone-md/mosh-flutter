//! One chat on two linked devices of Alice and on Bob's.
use super::linked_fixture::{Device, Linked};
use super::DEVICE_CHANNEL;
use crate::device_link::identity::DeviceIdentity;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn a_trusted_chat_reaches_both_of_alices_devices() {
    let mut linked = Linked::new("mosh-linked-trusted");
    let chat = linked.chat(true);
    linked
        .bob
        .runtime
        .send_message(&chat, "Привет".to_string())
        .unwrap();
    linked.step(6);
    for device in [&mut linked.alice, &mut linked.alice2] {
        assert!(device.bodies(&chat).contains(&"Привет".to_string()));
    }
}

#[test]
fn an_anonymous_chat_reaches_every_device_at_its_own_onion_and_never_directly() {
    let mut linked = Linked::new("mosh-linked-anonymous");
    let chat = linked.chat(false);
    linked
        .bob
        .runtime
        .send_message(&chat, "Через Tor".to_string())
        .unwrap();
    linked
        .alice2
        .runtime
        .send_message(&chat, "С ноутбука".to_string())
        .unwrap();
    linked.step(8);
    for device in [&mut linked.alice, &mut linked.alice2] {
        assert!(device.bodies(&chat).contains(&"Через Tor".to_string()));
    }
    for device in [&mut linked.bob, &mut linked.alice] {
        assert!(device.bodies(&chat).contains(&"С ноутбука".to_string()));
    }
    let bob = linked.bob.account.clone();
    assert_eq!(linked.direct.stream_attempts(&bob), 0);
    assert!(linked.direct.connect_requests(&bob).is_empty());
    assert!(linked.direct.rooms_opened(&bob).is_empty());
}

#[test]
fn blocking_a_chat_on_one_device_closes_it_on_the_other() {
    let mut linked = Linked::new("mosh-linked-block");
    let chat = linked.chat(true);
    linked.alice.runtime.block_contact_chat(&chat).unwrap();
    crate::contact_address::tests::sync_books(&linked.alice.store, &linked.alice2.store);
    linked.step(2);
    assert!(
        linked.alice2.runtime.poll_session(&chat).is_err(),
        "the linked device closed its copy"
    );
}

#[test]
fn trust_taken_back_on_one_device_holds_on_the_other() {
    let mut linked = Linked::new("mosh-linked-untrust");
    let chat = linked.chat(true);
    let untrusted = linked
        .alice
        .runtime
        .set_contact_trusted(&chat, false)
        .unwrap();
    assert!(!untrusted.trusted);
    crate::contact_address::tests::sync_books(&linked.alice.store, &linked.alice2.store);
    linked.step(1);
    assert!(!linked.alice2.runtime.poll_session(&chat).unwrap().trusted);
    linked
        .alice2
        .runtime
        .set_contact_trusted(&chat, true)
        .unwrap();
    crate::contact_address::tests::sync_books(&linked.alice.store, &linked.alice2.store);
    linked.step(1);
    assert!(linked.alice.runtime.poll_session(&chat).unwrap().trusted);
}

// Alice links her laptop into the chat. Her admission of it reaches Bob
// before any frame of the new epoch does: Alice wrote that epoch, so Bob can
// call her at once.
#[test]
fn a_contact_who_links_a_device_can_be_called_at_once() {
    let mut linked = Linked::new("mosh-linked-call");
    let chat = linked.handshake(true);
    let admitted = Arc::new(AtomicBool::new(false));
    for alice in [&linked.alice.account, &linked.alice2.account] {
        let admitted = admitted.clone();
        linked
            .direct
            .drop_frames(alice, &linked.bob.account, move |channel, _| {
                if channel == DEVICE_CHANNEL {
                    admitted.store(true, Ordering::SeqCst);
                }
                admitted.load(Ordering::SeqCst) && channel != DEVICE_CHANNEL
            });
    }
    linked.step_until("Bob takes in Alice's laptop", |linked| {
        linked.bob.members(&chat) > 2
    });

    assert!(linked.bob.runtime.call_start(&chat).is_ok());
}

// Alice's phone offers a new chat to her laptop and tablet at once. It
// admits the laptop first, then the tablet into the epoch after, so the
// tablet's Welcome holds more clients than the offer it answered.
#[test]
fn a_chat_offered_to_two_linked_devices_at_once_reaches_both() {
    let mut linked = Linked::new("mosh-linked-third");
    linked.link_tablet();
    linked.step(3);
    let chat = linked.chat(true);
    linked.step_until("the tablet joins the chat", |linked| {
        linked.tablet.as_ref().unwrap().members(&chat) > 3
    });
    linked
        .bob
        .runtime
        .send_message(&chat, "Всем трём".to_string())
        .unwrap();
    linked.step(6);
    let tablet = linked.tablet.as_mut().unwrap();
    assert!(tablet.bodies(&chat).contains(&"Всем трём".to_string()));
    for device in [&linked.alice, &linked.alice2, &linked.bob] {
        assert_eq!(device.members(&chat), 4);
    }
}

// The phone admits the tablet into an epoch that holds the laptop, after
// the tablet has heard the laptop was revoked. The tablet refuses an epoch
// that holds a device its own roster revoked.
#[test]
fn a_joining_device_refuses_an_epoch_that_holds_a_device_it_knows_revoked() {
    let mut linked = Linked::new("mosh-linked-revoked");
    linked.link_tablet();
    linked.step(3);
    let held = Arc::new(AtomicBool::new(false));
    let hold = held.clone();
    let tablet = linked.tablet.as_ref().unwrap().account.clone();
    linked
        .direct
        .drop_frames(&linked.alice.account, &tablet, move |channel, _| {
            channel == DEVICE_CHANNEL && hold.load(Ordering::SeqCst)
        });
    let chat = linked.handshake(true);
    linked.step_until("the tablet answers the offer", |linked| {
        linked
            .tablet
            .as_ref()
            .unwrap()
            .runtime
            .sessions
            .holds(&chat)
    });
    held.store(true, Ordering::SeqCst);
    let tablet_id = DeviceIdentity::open(linked.tablet.as_ref().unwrap().store.clone(), &tablet)
        .unwrap()
        .device()
        .device_id
        .clone();
    linked.step_until("the phone admits the tablet", |linked| {
        admitting(&linked.alice, &chat).is_some_and(|device| device == tablet_id)
    });
    linked.revoke_alice2_on_tablet();
    held.store(false, Ordering::SeqCst);
    linked.step(6);

    assert_eq!(linked.alice.members(&chat), 4);
    assert_eq!(linked.tablet.as_ref().unwrap().members(&chat), 0);
}

/// The device whose admission `device` is delivering in `chat`.
fn admitting(device: &Device, chat: &str) -> Option<String> {
    let session = device.runtime.sessions.get(chat)?;
    let delivery = session.membership.as_ref()?.delivery.as_ref()?;
    Some(delivery.admission.request.claim.device_id.clone())
}
