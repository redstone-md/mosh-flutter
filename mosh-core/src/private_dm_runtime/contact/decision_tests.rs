//! The owner's Delete and Block on the memory network: what they remove,
//! what stays out afterwards, across restarts, and what the opener sees.
use super::tests::{installation, open, requests, restart, service, Installation};
use super::*;
use crate::contact_address::ContactRequestStatus;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

/// Services both sides `rounds` times at `now`, so repeats that are due at
/// `now` are sent and answered.
fn service_at(installations: &mut [&mut Installation], now: u64, rounds: usize) {
    for _ in 0..rounds {
        for installation in installations.iter_mut() {
            installation.runtime.drain_inbound_at(now);
        }
    }
}

fn status(opener: &mut Installation) -> ContactRequestStatus {
    requests(opener)[0].status
}

/// The opener drops its own request and opens the address again, which
/// starts a request with a new id from the same Moss id.
fn ask_again(opener: &mut Installation, link: &str, old: &str) -> String {
    opener.runtime.delete_contact_request(old).unwrap();
    assert!(requests(opener).is_empty());
    let again = open(opener, link, "Боря");
    assert_ne!(again, old);
    again
}

#[test]
fn a_deleted_request_does_not_come_back_from_repeats_or_after_restart() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-delete");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    // The owner's acknowledgements are lost, so the opener keeps repeating.
    net.refuse_publishes(&owner.peer, true);
    let request = open(&mut opener, &link, "Боря");
    opener
        .runtime
        .send_contact_request_text(&request, "Привет".into())
        .unwrap();
    let now = now_ms();
    service_at(&mut [&mut owner, &mut opener], now, 2);
    let incoming = requests(&mut owner)[0].request_id.clone();

    owner.runtime.delete_contact_request(&incoming).unwrap();
    assert!(requests(&mut owner).is_empty());
    service_at(&mut [&mut owner, &mut opener], now + 2_500, 3);
    assert!(requests(&mut owner).is_empty(), "a repeat brought it back");

    let store = owner.store.clone();
    drop(owner);
    let mut owner = restart(&net, 1, store);
    net.refuse_publishes(&owner.peer, false);
    service_at(&mut [&mut owner, &mut opener], now + 10_000, 3);
    assert!(requests(&mut owner).is_empty(), "back after restart");
    assert_eq!(
        status(&mut opener),
        ContactRequestStatus::Sending,
        "the opener is told nothing"
    );

    ask_again(&mut opener, &link, &request);
    service(&mut [&mut owner, &mut opener]);
    assert_eq!(requests(&mut owner).len(), 1, "a new request may come");
}

#[test]
fn a_blocked_opener_cannot_ask_again_through_the_address_even_after_restart() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-block");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let mut other = installation(&net, &dir, 3);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();

    owner.runtime.block_contact_request(&incoming).unwrap();
    assert!(requests(&mut owner).is_empty());
    let store = owner.store.clone();
    drop(owner);
    let mut owner = restart(&net, 1, store);

    let again = ask_again(&mut opener, &link, &request);
    opener
        .runtime
        .send_contact_request_text(&again, "Это снова я".into())
        .unwrap();
    open(&mut other, &link, "Вера");
    service(&mut [&mut owner, &mut opener, &mut other]);
    let received = requests(&mut owner);
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].name, "Вера");
    assert_eq!(
        status(&mut opener),
        ContactRequestStatus::Sending,
        "frames from a blocked Moss id are dropped unacknowledged"
    );
}

#[test]
fn deleting_an_accepted_request_closes_its_invitation() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-delete-accepted");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();
    net.refuse_publishes(&owner.peer, true);
    let accepted = owner.runtime.accept_contact_request(&incoming).unwrap();
    assert!(accepted.chat_session_id.is_some());

    owner.runtime.delete_contact_request(&incoming).unwrap();
    assert!(
        owner.runtime.list_pending_invites().unwrap().is_empty(),
        "the minted invitation is closed, not left as a saved one"
    );
    net.refuse_publishes(&owner.peer, false);
    service_at(&mut [&mut owner, &mut opener], now_ms() + 120_000, 6);
    assert!(requests(&mut owner).is_empty());
    assert!(owner.runtime.list_sessions().unwrap().sessions.is_empty());
    assert!(opener.runtime.list_sessions().unwrap().sessions.is_empty());
}

#[test]
fn blocking_an_accepted_chat_lists_its_counterpart_and_closes_the_chat() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-block-chat");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    service(&mut [&mut owner, &mut opener]);
    let chat = owner.runtime.list_sessions().unwrap().sessions[0]
        .session_id
        .clone();
    let signer = hex::encode(opener.runtime.session_signer_public(&chat).unwrap());

    owner.runtime.block_contact_chat(&chat).unwrap();
    assert!(owner.runtime.list_sessions().unwrap().sessions.is_empty());
    let book = AddressBook::open(owner.store.clone()).unwrap();
    assert!(book.decisions.blocks(&opener.peer.as_str().into()));
    assert!(book
        .decisions
        .blocked_signers()
        .any(|blocked| blocked == signer));

    opener.runtime.close_session(&chat).unwrap();
    open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    assert!(requests(&mut owner).is_empty());
}

#[test]
fn deciding_on_a_request_that_is_gone_says_so() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-decide-missing");
    let mut owner = installation(&net, &dir, 1);
    owner.runtime.ensure_contact_address("Аня").unwrap();
    let missing = "00".repeat(16);
    assert_eq!(
        owner.runtime.delete_contact_request(&missing),
        Err(ContactAddressError::MissingRequest)
    );
    assert_eq!(
        owner.runtime.block_contact_request(&missing),
        Err(ContactAddressError::MissingRequest)
    );
}

#[test]
fn a_chat_from_a_one_time_invitation_never_becomes_a_request() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-one-time");
    let mut owner = installation(&net, &dir, 1);
    let mut guest = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &guest.peer, PeerTransport::Direct);
    owner.runtime.ensure_contact_address("Аня").unwrap();
    let invite = owner
        .runtime
        .create_invite(StartSessionRequest {
            display_name: "Аня".into(),
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
    guest
        .runtime
        .accept_invite(AcceptInviteRequest {
            invite_uri: invite.invite_uri,
            display_name: "Боря".into(),
            listen_port: 0,
            static_peer: None,
            in_person: false,
        })
        .unwrap();
    service(&mut [&mut owner, &mut guest]);
    for side in [&mut owner, &mut guest] {
        assert_eq!(side.runtime.list_sessions().unwrap().sessions.len(), 1);
        assert!(requests(side).is_empty());
    }
}

#[test]
fn deciding_the_last_request_of_a_reset_address_closes_its_old_room() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-decide-reset");
    let mut owner = installation(&net, &dir, 1);
    let mut deleted = installation(&net, &dir, 2);
    let mut blocked = installation(&net, &dir, 3);
    let old = owner.runtime.ensure_contact_address("Аня").unwrap();
    let room = crate::contact_address::ContactLink::parse(&old)
        .unwrap()
        .route()
        .room();
    open(&mut deleted, &old, "Боря");
    open(&mut blocked, &old, "Вера");
    service(&mut [&mut owner, &mut deleted, &mut blocked]);
    owner.runtime.reset_contact_address().unwrap();
    let pending = requests(&mut owner);

    owner
        .runtime
        .delete_contact_request(&pending[0].request_id)
        .unwrap();
    service(&mut [&mut owner]);
    assert!(net.in_anonymous_room(&owner.peer, &room), "one still waits");
    owner
        .runtime
        .block_contact_request(&pending[1].request_id)
        .unwrap();
    service(&mut [&mut owner]);
    assert!(!net.in_anonymous_room(&owner.peer, &room));
}
