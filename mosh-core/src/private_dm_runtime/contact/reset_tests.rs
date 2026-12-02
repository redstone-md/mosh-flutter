//! Resetting the address (ADR 0056, "Reset") between independent runtimes
//! on the memory network.
use super::*;

fn room_of(link: &str) -> String {
    crate::contact_address::ContactLink::parse(link)
        .unwrap()
        .route()
        .room()
}

/// The names on the owner's incoming requests, sorted.
fn incoming_names(owner: &mut Installation) -> Vec<String> {
    let mut names: Vec<String> = requests(owner)
        .into_iter()
        .filter(|request| request.incoming)
        .map(|request| request.name)
        .collect();
    names.sort();
    names
}

#[test]
fn after_a_reset_the_old_link_admits_no_one_new_while_its_chats_and_requests_go_on() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset");
    let mut owner = installation(&net, &dir, 1);
    let mut chatting = installation(&net, &dir, 2);
    let mut waiting = installation(&net, &dir, 3);
    let mut late = installation(&net, &dir, 4);
    let mut fresh = installation(&net, &dir, 5);
    for opener in [&chatting, &waiting, &late, &fresh] {
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    }
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut chatting, &old, "Боря");
    service(&mut [&mut owner, &mut chatting]);
    let first = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&first).unwrap();
    service(&mut [&mut owner, &mut chatting]);
    let chat = chatting.runtime.list_sessions().unwrap().sessions[0]
        .session_id
        .clone();
    open(&mut waiting, &old, "Вера");
    service(&mut [&mut owner, &mut waiting]);

    let new = owner.runtime.reset_contact_address().unwrap();
    assert_ne!(new, old);
    assert_eq!(owner.runtime.ensure_contact_address("Аня").unwrap(), new);
    assert!(net.in_anonymous_room(&owner.peer, &room_of(&new)));
    assert!(
        net.in_anonymous_room(&owner.peer, &room_of(&old)),
        "the old room stays while Вера waits"
    );

    open(&mut late, &old, "Гоша");
    open(&mut fresh, &new, "Даша");
    service(&mut [&mut owner, &mut waiting, &mut late, &mut fresh]);
    assert_eq!(incoming_names(&mut owner), ["Вера", "Даша"]);
    assert_eq!(requests(&mut late)[0].status, ContactRequestStatus::Sending);
    assert_eq!(
        requests(&mut fresh)[0].status,
        ContactRequestStatus::Delivered
    );

    owner
        .runtime
        .send_message(&chat, "после сброса".into())
        .unwrap();
    service(&mut [&mut owner, &mut chatting]);
    assert!(bodies(&mut chatting, &chat)
        .iter()
        .any(|(_, body, _)| body == "после сброса"));

    let vera = requests(&mut owner)
        .into_iter()
        .find(|request| request.name == "Вера")
        .unwrap()
        .request_id;
    owner.runtime.accept_contact_request(&vera).unwrap();
    service(&mut [&mut owner, &mut waiting, &mut late]);
    assert_eq!(waiting.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(
        !net.in_anonymous_room(&owner.peer, &room_of(&old)),
        "the old room closes with its last undecided request"
    );
    assert_eq!(incoming_names(&mut owner), ["Даша"]);
}

#[test]
fn a_request_received_before_a_reset_can_be_accepted_after_a_restart() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset-restart");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut opener, &old, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let new = owner.runtime.reset_contact_address().unwrap();

    let store = owner.store.clone();
    drop(owner);
    let mut owner = restart(&net, 1, store);
    service(&mut [&mut owner, &mut opener]);
    assert!(net.in_anonymous_room(&owner.peer, &room_of(&old)));
    assert_eq!(owner.runtime.ensure_contact_address("Аня").unwrap(), new);
    let pending = requests(&mut owner);
    assert_eq!(pending.len(), 1);
    owner
        .runtime
        .accept_contact_request(&pending[0].request_id)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    assert_eq!(opener.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(!net.in_anonymous_room(&owner.peer, &room_of(&old)));
}

#[test]
fn a_reset_without_undecided_requests_leaves_the_old_room_at_once() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset-idle");
    let mut owner = installation(&net, &dir, 1);
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    let new = owner.runtime.reset_contact_address().unwrap();
    assert!(!net.in_anonymous_room(&owner.peer, &room_of(&old)));
    assert!(net.in_anonymous_room(&owner.peer, &room_of(&new)));
}

#[test]
fn the_own_old_link_is_refused_while_its_room_still_serves_requests() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset-own");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut opener, &old, "Боря");
    service(&mut [&mut owner, &mut opener]);
    owner.runtime.reset_contact_address().unwrap();

    assert_eq!(
        owner.runtime.open_contact_address(&old, "Аня"),
        Err(ContactAddressError::OwnAddress)
    );
    assert!(net.in_anonymous_room(&owner.peer, &room_of(&old)));
    let pending = requests(&mut owner);
    assert_eq!(pending.len(), 1);
    owner
        .runtime
        .accept_contact_request(&pending[0].request_id)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    assert_eq!(opener.runtime.list_sessions().unwrap().sessions.len(), 1);
}

#[test]
fn every_older_own_link_is_refused_after_its_room_is_gone_and_after_a_restart() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset-past");
    let mut owner = installation(&net, &dir, 1);
    let first = owner.runtime.ensure_contact_address("Аня").unwrap();
    let second = owner.runtime.reset_contact_address().unwrap();
    owner.runtime.reset_contact_address().unwrap();
    let mut owner = restarted(&net, owner);

    for old in [&first, &second] {
        assert!(!net.in_anonymous_room(&owner.peer, &room_of(old)));
        assert_eq!(
            owner.runtime.open_contact_address(old, "Аня"),
            Err(ContactAddressError::OwnAddress)
        );
    }
}
