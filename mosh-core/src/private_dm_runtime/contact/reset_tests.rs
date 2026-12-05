//! Resetting the address (ADR 0056, "Reset") between independent runtimes
//! on the memory network.
use super::*;

fn room_of(link: &str) -> String {
    crate::contact_address::ContactLink::parse(link)
        .unwrap()
        .route()
        .room()
}

/// The .onions a link points at: its host keys are the onion service keys.
fn onions_of(link: &str) -> Vec<crate::onion_address::OnionAddress> {
    let link = crate::contact_address::ContactLink::parse(link).unwrap();
    link.hosts
        .into_iter()
        .map(crate::onion_address::OnionAddress::from_bytes)
        .collect()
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

/// An owner that reset its address while Боря chats through the old link
/// and Вера's request through it waits.
struct Reset {
    net: Arc<MemoryNet>,
    dir: TempDirectory,
    owner: Installation,
    chatting: Installation,
    waiting: Installation,
    chat: String,
    old: String,
    new: String,
}

fn reset_with_a_chat_and_a_waiting_request(name: &str) -> Reset {
    let net = MemoryNet::new();
    let dir = TempDirectory::new(name);
    let mut owner = installation(&net, &dir, 1);
    let mut chatting = installation(&net, &dir, 2);
    let mut waiting = installation(&net, &dir, 3);
    for opener in [&chatting, &waiting] {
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
    Reset {
        net,
        dir,
        owner,
        chatting,
        waiting,
        chat,
        old,
        new,
    }
}

#[test]
fn after_a_reset_the_old_link_admits_no_one_new() {
    let Reset {
        net,
        dir,
        mut owner,
        mut waiting,
        old,
        new,
        ..
    } = reset_with_a_chat_and_a_waiting_request("mosh-contact-reset");
    assert_ne!(new, old);
    assert_ne!(onions_of(&new), onions_of(&old), "new .onions");
    assert_eq!(owner.runtime.ensure_contact_address("Аня").unwrap(), new);
    assert!(net.on_contact_route(&owner.peer, &room_of(&new)));
    assert!(
        net.on_contact_route(&owner.peer, &room_of(&old)),
        "the old room stays while Вера waits"
    );
    let mut late = installation(&net, &dir, 4);
    let mut fresh = installation(&net, &dir, 5);
    for opener in [&late, &fresh] {
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    }
    open(&mut late, &old, "Гоша");
    open(&mut fresh, &new, "Даша");
    service(&mut [&mut owner, &mut waiting, &mut late, &mut fresh]);
    assert_eq!(incoming_names(&mut owner), ["Вера", "Даша"]);
    assert_eq!(requests(&mut late)[0].status, ContactRequestStatus::Sending);
    assert_eq!(
        requests(&mut fresh)[0].status,
        ContactRequestStatus::Delivered
    );
}

#[test]
fn a_chat_that_came_through_the_old_link_goes_on_after_a_reset() {
    let Reset {
        mut owner,
        mut chatting,
        chat,
        ..
    } = reset_with_a_chat_and_a_waiting_request("mosh-contact-reset-chat");
    owner
        .runtime
        .send_message(&chat, "после сброса".into())
        .unwrap();
    service(&mut [&mut owner, &mut chatting]);
    assert!(bodies(&mut chatting, &chat)
        .iter()
        .any(|(_, body, _)| body == "после сброса"));
}

#[test]
fn the_old_room_closes_once_its_last_waiting_request_is_accepted() {
    let Reset {
        net,
        mut owner,
        mut waiting,
        old,
        ..
    } = reset_with_a_chat_and_a_waiting_request("mosh-contact-reset-close");
    let vera = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&vera).unwrap();
    service(&mut [&mut owner, &mut waiting]);
    assert_eq!(waiting.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(
        !net.on_contact_route(&owner.peer, &room_of(&old)),
        "the old room closes with its last undecided request"
    );
    assert!(incoming_names(&mut owner).is_empty());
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
    assert!(net.on_contact_route(&owner.peer, &room_of(&old)));
    assert_eq!(owner.runtime.ensure_contact_address("Аня").unwrap(), new);
    let pending = requests(&mut owner);
    assert_eq!(pending.len(), 1);
    owner
        .runtime
        .accept_contact_request(&pending[0].request_id)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    assert_eq!(opener.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert!(!net.on_contact_route(&owner.peer, &room_of(&old)));
}

#[test]
fn a_reset_without_undecided_requests_leaves_the_old_room_at_once() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reset-idle");
    let mut owner = installation(&net, &dir, 1);
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    let new = owner.runtime.reset_contact_address().unwrap();
    assert!(!net.on_contact_route(&owner.peer, &room_of(&old)));
    assert!(net.on_contact_route(&owner.peer, &room_of(&new)));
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
        owner.runtime.open_contact_address(&old, "Аня", false),
        Err(ContactAddressError::OwnAddress)
    );
    assert!(net.on_contact_route(&owner.peer, &room_of(&old)));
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
        assert!(!net.on_contact_route(&owner.peer, &room_of(old)));
        assert_eq!(
            owner.runtime.open_contact_address(old, "Аня", false),
            Err(ContactAddressError::OwnAddress)
        );
    }
}
