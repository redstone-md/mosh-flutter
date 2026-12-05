//! The contact address between two device-link runtimes over captured
//! packets (ADR 0056), on the pair the name tests use.
use super::*;
use crate::contact_address::{
    lock, shared_book, AddressBook, IncomingRequest, RequestIntro, SharedBook,
};

fn book(runtime: &DeviceLinkRuntime) -> SharedBook {
    shared_book(runtime.identity.persistence()).unwrap()
}

fn with_book<T>(runtime: &DeviceLinkRuntime, action: impl FnOnce(&mut AddressBook) -> T) -> T {
    action(&mut lock(&book(runtime)))
}

fn request(id: u8, address: &str) -> IncomingRequest {
    IncomingRequest {
        intro: RequestIntro {
            request_id: [id; 16],
            opener: format!("opener-{id}").into(),
            name: "Боря".into(),
            reply_key: [1; 32],
            request_key: [2; 32],
            proof: Vec::new(),
            met: None,
        },
        texts: Vec::new(),
        received_ms: 1,
        accepted: None,
        address: address.to_string(),
    }
}

impl Pair {
    /// One elapsed contact cadence and every reply to it; the packets sent.
    fn contact_tick(&mut self) -> usize {
        let mut sent = 0;
        for runtime in [&mut self.left, &mut self.right] {
            runtime.contact_sync.last_pull = None;
            runtime.sync_contact().unwrap();
        }
        for _ in 0..64 {
            let left = std::mem::take(&mut self.left.transport.sent_packets);
            let right = std::mem::take(&mut self.right.transport.sent_packets);
            if left.is_empty() && right.is_empty() {
                return sent;
            }
            sent += left.len() + right.len();
            for packet in left {
                self.right.receive(&packet).unwrap();
            }
            for packet in right {
                self.left.receive(&packet).unwrap();
            }
        }
        panic!("contact replies did not settle within one cadence");
    }

    /// Ticks until a cadence sends nothing.
    fn settle_contact(&mut self) {
        for _ in 0..4 {
            if self.contact_tick() == 0 {
                return;
            }
        }
        panic!("contact address sync kept pulling");
    }
}

/// Devices that filled up apart keep different requests until some are
/// decided. Meanwhile they do not pull each other's rows every cadence, and
/// a later change still travels.
#[test]
fn devices_that_differ_past_the_limits_pull_again_only_after_a_change() {
    let mut pair = Pair::new();
    pair.settle();
    pair.left.reload_contact().unwrap();
    pair.right.reload_contact().unwrap();
    with_book(&pair.left, |book| book.show("Аня")).unwrap();
    pair.settle_contact();
    let address = with_book(&pair.right, |book| book.address.current()).unwrap();
    for id in 0..50 {
        with_book(&pair.left, |book| {
            book.requests.save_incoming(request(id, &address))
        })
        .unwrap();
        with_book(&pair.right, |book| {
            book.requests.save_incoming(request(100 + id, &address))
        })
        .unwrap();
    }

    pair.settle_contact();

    let reset = with_book(&pair.left, |book| book.reset()).unwrap();
    assert!(pair.contact_tick() > 0, "a change is pulled");
    pair.settle_contact();
    assert_eq!(
        with_book(&pair.right, |book| book.show("Аня")).unwrap(),
        reset
    );
}

/// A choice made on one device reaches the other even when the word that
/// it changed is lost, as when the other device's node moved while it was
/// told (MOSH-178).
#[test]
fn a_change_reaches_the_other_device_when_the_word_that_it_changed_is_lost() {
    let mut pair = Pair::new();
    pair.settle();
    pair.left.reload_contact().unwrap();
    pair.right.reload_contact().unwrap();
    pair.settle_contact();
    let now = crate::conversation::now_ms();
    with_book(&pair.left, |book| {
        book.choices.choose_trust("chat", false, now)
    })
    .unwrap();

    pair.left.contact_sync.last_pull = None;
    pair.left.sync_contact().unwrap();
    for packet in std::mem::take(&mut pair.left.transport.sent_packets) {
        pair.right.receive(&packet).unwrap();
    }
    for packet in std::mem::take(&mut pair.right.transport.sent_packets) {
        pair.left.receive(&packet).unwrap();
    }
    let lost = std::mem::take(&mut pair.left.transport.sent_packets);
    assert_eq!(lost.len(), 1, "left tells right what it saved");
    pair.settle_contact();

    assert_eq!(
        with_book(&pair.right, |book| book.choices.trusted("chat")),
        Some(false)
    );
}
