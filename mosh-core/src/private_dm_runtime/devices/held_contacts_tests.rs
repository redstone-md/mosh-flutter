//! A linked device meets no contact on Moss that a sibling of it holds
//! back, and meets every other trusted contact there (ADR 0059).
use super::super::state_tests::{accept, invite};
use super::linked_fixture::{Contact, Device, Linked};
use super::DEVICE_CHANNEL;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The device packet in `payload`, or null.
fn packet(payload: &[u8]) -> serde_json::Value {
    serde_json::from_slice(payload).unwrap_or_default()
}

/// The chat a device packet in `payload` offers, if it is an offer.
fn offered(payload: &[u8]) -> Option<String> {
    let offer = &packet(payload)["message"]["Offer"]["session_id"];
    offer.as_str().map(str::to_string)
}

/// Whether `payload` is a device packet offering `session`.
fn offers(payload: &[u8], session: &str) -> bool {
    offered(payload).is_some_and(|offered| offered == session)
}

/// Whether `payload` tells a sibling the contacts its sender holds back.
fn tells_held(payload: &[u8]) -> bool {
    !packet(payload)["message"]["HeldContacts"].is_null()
}

/// Alice and Carol share a chat she trusts. Returns it once Alice's
/// laptop holds it and a few steps passed.
fn chat_with_carol(linked: &mut Linked) -> String {
    let chat = linked.handshake_with(Contact::Carol, true);
    linked.step_until("Alice's laptop joins the chat with Carol", |linked| {
        Linked::members(&linked.alice2, &chat) > 2
    });
    linked.step(3);
    chat
}

/// `device` opened rooms on Moss, and every one it ever opened is one
/// `contact` opened too: it met that contact there and no one else.
fn meets_only(linked: &Linked, device: &Device, contact: &Device) {
    let rooms = linked.rooms_on_moss(device);
    assert!(!rooms.is_empty(), "it meets no one on Moss");
    let theirs = linked.rooms_on_moss(contact);
    assert!(
        rooms.is_subset(&theirs),
        "it opened a room on Moss without them"
    );
}

/// The laptop opened rooms on Moss only with Carol, ever, and sends
/// `with_bob` through Tor only.
fn laptop_meets_carol_but_not_bob(linked: &mut Linked, with_carol: &str, with_bob: &str) {
    meets_only(linked, &linked.alice2, &linked.carol);
    assert!(!Linked::anonymous(&mut linked.alice2, with_carol));
    assert!(Linked::anonymous(&mut linked.alice2, with_bob));
}

// Once Alice told her laptop what she holds back, it meets Bob, whom she
// trusts, on Moss: they share the chat's room, and his message reaches it
// with Tor between them cut.
#[test]
fn a_new_device_meets_a_trusted_contact_on_moss() {
    let mut linked = Linked::new("mosh-linked-meets-trusted");
    let chat = linked.chat(true);
    linked.step(3);
    meets_only(&linked, &linked.alice2, &linked.bob);
    assert!(!Linked::anonymous(&mut linked.alice2, &chat));

    let (bob, laptop) = (&linked.bob.account, &linked.alice2.account);
    linked.tor.drop_frames(bob, laptop, |_, _| true);
    let text = "Напрямую".to_string();
    linked
        .bob
        .runtime
        .send_message(&chat, text.clone())
        .unwrap();
    linked.step(2);
    assert!(Linked::bodies(&mut linked.alice2, &chat).contains(&text));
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
    let with_carol = chat_with_carol(&mut linked);

    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

/// Alice holds a chat she keeps from Bob, whose offers never reach her
/// laptop, and one she trusts him in, which does.
fn untrusted_chat_lost_on_the_way(name: &str) -> (Linked, String) {
    let mut linked = Linked::new(name);
    let untrusted = linked.handshake(false);
    linked.direct.drop_frames(
        &linked.alice.account,
        &linked.alice2.account,
        move |channel, payload| channel == DEVICE_CHANNEL && offers(payload, &untrusted),
    );
    let trusted = linked.chat(true);
    (linked, trusted)
}

// The laptop never holds the chat Alice keeps from Bob, and still keeps
// Bob off Moss, as Alice does.
#[test]
fn a_chat_never_offered_to_a_new_device_keeps_its_contact_off_moss_there() {
    let (mut linked, trusted) = untrusted_chat_lost_on_the_way("mosh-linked-unoffered");
    let with_carol = chat_with_carol(&mut linked);

    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

// The laptop restarts. What Alice told it she holds back comes back from
// its store before any chat it holds opens on Moss.
#[test]
fn a_new_device_restarted_keeps_holding_back_what_its_sibling_does() {
    let (mut linked, trusted) = untrusted_chat_lost_on_the_way("mosh-linked-unoffered-restart");
    linked.restart_alice2();
    let with_carol = chat_with_carol(&mut linked);

    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

// Alice keeps a chat from Bob whose MLS state did not come back after a
// restart, so it is kept only as a record and cannot be offered. Her
// laptop still never meets Bob on Moss in the chat she trusts him in.
#[test]
fn a_chat_that_failed_to_restore_on_a_sibling_keeps_its_contact_from_a_new_device() {
    let mut linked = Linked::new("mosh-linked-broken-sibling");
    let untrusted = linked.handshake(false);
    (linked.alice.store)
        .put_mls_snapshot(&untrusted, b"not an MLS group")
        .unwrap();
    linked.restart_alice();
    let trusted = linked.chat(true);
    let with_carol = chat_with_carol(&mut linked);

    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

// Alice asked Bob for a chat he never answers, and keeps it from him. The
// chat she trusts him in still reaches her laptop, which keeps Bob off
// Moss and meets Carol there.
#[test]
fn a_chat_its_contact_never_answers_holds_back_that_contact_alone() {
    let mut linked = Linked::new("mosh-linked-unanswered");
    let trusted = linked.handshake(true);
    let unanswered = invite(&mut linked.bob.runtime);
    assert!(linked.bob.runtime.tear_down_session(&unanswered.session_id));
    accept(&mut linked.alice.runtime, &unanswered);
    linked.step_until("Alice's laptop joins the trusted chat", |linked| {
        Linked::members(&linked.alice2, &trusted) > 2
    });
    let with_carol = chat_with_carol(&mut linked);

    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

// Alice's laptop is revoked and linked again, and Alice's word on what she
// holds back is lost on the way to it. What she told its earlier link
// does not count: the laptop never meets Bob on Moss. Once her word
// arrives, the laptop meets Carol there, and still not Bob.
#[test]
fn a_device_linked_again_waits_for_its_siblings_anew() {
    let mut linked = Linked::new("mosh-linked-relinked");
    linked.step(2);
    linked.relink_alice2();
    let untrusted = linked.handshake(false);
    let (alice, laptop) = (linked.alice.account.clone(), linked.alice2.account.clone());
    let kept = untrusted.clone();
    linked
        .direct
        .drop_frames(&alice, &laptop, move |channel, payload| {
            channel == DEVICE_CHANNEL && (offers(payload, &kept) || tells_held(payload))
        });
    let trusted = linked.chat(true);
    linked.step(3);

    assert!(linked.rooms_on_moss(&linked.alice2).is_empty());
    assert!(Linked::anonymous(&mut linked.alice2, &trusted));

    linked
        .direct
        .drop_frames(&alice, &laptop, move |channel, payload| {
            channel == DEVICE_CHANNEL && offers(payload, &untrusted)
        });
    let with_carol = chat_with_carol(&mut linked);
    laptop_meets_carol_but_not_bob(&mut linked, &with_carol, &trusted);
}

// The laptop already meets Bob on Moss when Alice starts a chat she keeps
// from him. The laptop is not offered it, and Alice's first word that she
// now holds Bob back is lost. The laptop still takes the chat with Bob
// off Moss, and brings it back once Alice trusts him there too.
#[test]
fn a_contact_held_back_later_leaves_moss_on_every_device() {
    let mut linked = Linked::new("mosh-linked-held-later");
    let trusted = linked.chat(true);
    linked.step(3);
    assert!(!Linked::anonymous(&mut linked.alice2, &trusted));
    let lost = Arc::new(AtomicBool::new(false));
    let kept = trusted.clone();
    linked.direct.drop_frames(
        &linked.alice.account,
        &linked.alice2.account,
        move |channel, payload| {
            let other_chat = offered(payload).is_some_and(|offered| offered != kept);
            let first_word = tells_held(payload) && !lost.swap(true, Ordering::SeqCst);
            channel == DEVICE_CHANNEL && (other_chat || first_word)
        },
    );
    let untrusted = linked.handshake(false);
    linked.step(3);
    assert!(Linked::anonymous(&mut linked.alice2, &trusted));

    (linked.alice.runtime)
        .set_contact_trusted(&untrusted, true)
        .unwrap();
    linked.step(3);
    assert!(!Linked::anonymous(&mut linked.alice2, &trusted));
}

// Alice's phone first told her laptop it holds no one back, then that it
// holds Bob back. The older word arrives last and its confirmation is
// lost, so the phone believes the laptop took the newer one. The laptop
// keeps the newer one and never meets Bob on Moss.
#[test]
fn an_older_word_arriving_late_never_replaces_a_newer_one() {
    let mut linked = Linked::new("mosh-linked-reordered-holds");
    let (alice, laptop) = (linked.alice.account.clone(), linked.alice2.account.clone());
    let held_up = Arc::new(Mutex::new(Vec::new()));
    let hold_up = |kept: Option<String>| {
        let held_up = held_up.clone();
        move |channel: &str, payload: &[u8]| {
            let words = channel == DEVICE_CHANNEL && tells_held(payload);
            if words {
                held_up.lock().unwrap().push(payload.to_vec());
            }
            words || kept.as_ref().is_some_and(|kept| offers(payload, kept))
        }
    };
    linked.direct.drop_frames(&alice, &laptop, hold_up(None));
    linked.step(2);
    let older = held_up.lock().unwrap()[0].clone();
    let untrusted = linked.handshake(false);
    linked
        .direct
        .drop_frames(&alice, &laptop, hold_up(Some(untrusted.clone())));
    let trusted = linked.chat(true);
    linked
        .direct
        .drop_frames(&alice, &laptop, move |channel, payload| {
            channel == DEVICE_CHANNEL && offers(payload, &untrusted)
        });
    linked.step(2);
    assert!(Linked::anonymous(&mut linked.alice2, &trusted));

    linked
        .direct
        .drop_frames(&laptop, &alice, |channel, payload| {
            channel == DEVICE_CHANNEL && !packet(payload)["message"]["HeldContactsTaken"].is_null()
        });
    let _ = linked.alice2.runtime.receive_device_packet(&older);
    linked.step(3);

    assert!(linked.rooms_on_moss(&linked.alice2).is_empty());
    assert!(Linked::anonymous(&mut linked.alice2, &trusted));
}

// Liveness: no sibling has to hand a new device every chat before it meets
// a trusted contact on Moss. Alice is letting her laptop into a chat she
// keeps from Bob, and Bob never confirms it, so her phone cannot hand the
// chat on; what the laptop hands on is lost. That chat still holds Bob
// back on her phone, and a tablet she links meanwhile meets Carol, whom
// she trusts, on Moss.
#[test]
fn liveness_a_new_device_meets_a_trusted_contact_while_no_sibling_can_hand_it_another_chat() {
    let mut linked = Linked::new("mosh-linked-waiting-ack");
    let untrusted = linked.handshake(false);
    let waiting = untrusted.clone();
    let (bob, alice) = (&linked.bob.account, &linked.alice.account);
    linked.tor.drop_frames(bob, alice, move |channel, payload| {
        channel == DEVICE_CHANNEL && packet(payload)["message"]["Ack"]["session_id"] == *waiting
    });
    let with_bob = linked.handshake(true);
    linked.step_until("Alice lets her laptop into the chat", |linked| {
        Linked::members(&linked.alice2, &untrusted) > 2
    });
    let with_carol = chat_with_carol(&mut linked);
    linked.link_tablet();
    let lost = untrusted.clone();
    let (laptop, tablet) = (
        &linked.alice2.account,
        &linked.tablet.as_ref().unwrap().account,
    );
    linked
        .direct
        .drop_frames(laptop, tablet, move |channel, payload| {
            channel == DEVICE_CHANNEL && offers(payload, &lost)
        });
    linked.step_until("the tablet joins the chat with Carol", |linked| {
        Linked::members(linked.tablet.as_ref().unwrap(), &with_carol) > 3
    });
    linked.step(3);

    assert!(Linked::anonymous(&mut linked.alice, &with_bob));
    meets_only(&linked, linked.tablet.as_ref().unwrap(), &linked.carol);
    let tablet = linked.tablet.as_mut().unwrap();
    assert!(!Linked::anonymous(tablet, &with_carol));
}
