//! One chat on two linked devices of Alice and on Bob's.
use super::super::state_tests::{accept, invite};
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

// Alice holds a chat she trusts Bob in and one she keeps from him, which
// cannot be offered to her new laptop until its claims are exchanged. The
// laptop joins the trusted chat first, and still never meets Bob on Moss.
#[test]
fn a_new_device_never_meets_a_contact_on_moss_another_chat_holds_back() {
    let mut linked = Linked::new("mosh-linked-held-back");
    let trusted = linked.handshake(true);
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

/// Whether `payload` is a device packet offering `session`.
fn offers(payload: &[u8], session: &str) -> bool {
    let packet: serde_json::Value = serde_json::from_slice(payload).unwrap_or_default();
    packet["message"]["Offer"]["session_id"] == session
}

/// Alice holds a chat she keeps from Bob, whose offers never reach her
/// laptop, and one she trusts him in, which does.
fn untrusted_chat_lost_on_the_way(name: &str) -> Linked {
    let mut linked = Linked::new(name);
    let untrusted = linked.handshake(false);
    linked.direct.drop_frames(
        &linked.alice.account,
        &linked.alice2.account,
        move |channel, payload| channel == DEVICE_CHANNEL && offers(payload, &untrusted),
    );
    linked.chat(true);
    linked
}

// Until the laptop holds every chat Alice offered it, it meets no contact
// on Moss.
#[test]
fn a_new_device_meets_no_contact_on_moss_before_it_holds_every_chat_offered() {
    let mut linked = untrusted_chat_lost_on_the_way("mosh-linked-unoffered");
    linked.step(4);

    assert!(linked
        .direct
        .rooms_opened(&linked.alice2.account)
        .is_empty());
}

// Alice asked Bob for a chat he never answers, and keeps it from him. The
// chat she trusts him in still reaches her laptop.
#[test]
fn a_chat_its_contact_never_answers_keeps_no_other_chat_from_a_new_device() {
    let mut linked = Linked::new("mosh-linked-unanswered");
    let trusted = linked.handshake(true);
    let unanswered = invite(&mut linked.bob.runtime);
    assert!(linked.bob.runtime.tear_down_session(&unanswered.session_id));
    accept(&mut linked.alice.runtime, &unanswered);

    linked.step_until("Alice's laptop joins the trusted chat", |linked| {
        Linked::members(&linked.alice2, &trusted) > 2
    });
    assert!(linked
        .direct
        .rooms_opened(&linked.alice2.account)
        .is_empty());
}

// The laptop restarts while it still waits for the chat Alice keeps from
// Bob. The trusted chat it holds comes back off Moss.
#[test]
fn a_new_device_restarted_before_every_chat_was_offered_meets_no_contact_on_moss() {
    let mut linked = untrusted_chat_lost_on_the_way("mosh-linked-unoffered-restart");
    linked.restart_alice2();
    linked.step(2);

    assert!(linked
        .direct
        .rooms_opened(&linked.alice2.account)
        .is_empty());
}
