//! One chat on two linked devices of Alice and on Bob's.
use super::linked_fixture::Linked;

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
