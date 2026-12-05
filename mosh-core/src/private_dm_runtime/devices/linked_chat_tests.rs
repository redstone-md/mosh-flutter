//! One chat on two linked devices of Alice and on Bob's.
use super::linked_fixture::Linked;
use super::DEVICE_CHANNEL;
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
        assert!(Linked::bodies(device, &chat).contains(&"Привет".to_string()));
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
        assert!(Linked::bodies(device, &chat).contains(&"Через Tor".to_string()));
    }
    for device in [&mut linked.bob, &mut linked.alice] {
        assert!(Linked::bodies(device, &chat).contains(&"С ноутбука".to_string()));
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
        Linked::members(&linked.bob, &chat) > 2
    });

    assert!(linked.bob.runtime.call_start(&chat).is_ok());
}

// Alice's laptop asked to join a chat she trusts Bob in, and the chat she
// keeps from him reaches it in the same step as that admission. The laptop
// knows both before either opens, so it never meets Bob on Moss.
#[test]
fn a_new_device_never_meets_a_contact_on_moss_another_chat_holds_back() {
    let mut linked = Linked::new("mosh-linked-held-back");
    let trusted = linked.handshake(true);
    linked.step_until("Alice's laptop asks to join", |linked| {
        linked.alice2.runtime.sessions.holds(&trusted)
    });
    linked.handshake(false);
    linked.step_until("Alice's laptop joins the trusted chat", |linked| {
        Linked::members(&linked.alice2, &trusted) > 2
    });
    linked.step(4);

    assert!(linked
        .direct
        .rooms_opened(&linked.alice2.account)
        .is_empty());
}
