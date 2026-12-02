//! The opener's side of Accept on the memory network: its request names the
//! chat it became until a read of the requests has shown that chat, so the
//! app can open the chat instead of losing the request.
use super::tests::{installation, joined_chat, open, requests, restarted, service, Installation};
use super::*;
use crate::contact_address::{ContactLink, ContactOpened};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

fn chats(installation: &mut Installation) -> Vec<String> {
    installation
        .runtime
        .list_sessions()
        .unwrap()
        .sessions
        .into_iter()
        .map(|session| session.session_id)
        .collect()
}

/// Owner and opener with the request delivered and accepted on the owner's
/// side; nothing of the Accept has reached the opener yet.
fn accepted(dir: &TempDirectory) -> (Arc<MemoryNet>, Installation, Installation, String) {
    let net = MemoryNet::new();
    let mut owner = installation(&net, dir, 1);
    let mut opener = installation(&net, dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.contact_address("Аня").unwrap();
    open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    (net, owner, opener, link)
}

#[test]
fn the_opener_request_names_its_chat_once_before_it_leaves() {
    let dir = TempDirectory::new("mosh-contact-joining");
    let (_net, mut owner, mut opener, link) = accepted(&dir);
    service(&mut [&mut owner, &mut opener]);

    let chat = joined_chat(&mut opener);
    assert_eq!(
        opener.runtime.open_contact_address(&link, "Боря").unwrap(),
        ContactOpened::Chat(chat)
    );
}

#[test]
fn a_repeated_invitation_joins_one_chat_whose_id_outlives_a_restart() {
    let dir = TempDirectory::new("mosh-contact-joining-restart");
    let (net, mut owner, mut opener, link) = accepted(&dir);
    let room = ContactLink::parse(&link).unwrap().route().room();
    // The owner repeats the invitation before the opener reads the first.
    owner.runtime.drain_inbound_at(now_ms() + 2_500);
    opener.runtime.drain_inbound_at(now_ms() + 2_500);
    let chat = chats(&mut opener);
    assert_eq!(chat.len(), 1, "the second invitation joins nothing");
    service(&mut [&mut owner, &mut opener]);

    let mut opener = restarted(&net, opener);
    service(&mut [&mut owner, &mut opener]);
    assert!(
        !net.in_anonymous_room(&opener.peer, &room),
        "route rejoined"
    );
    assert_eq!(joined_chat(&mut opener), chat[0]);
}

#[test]
fn a_join_a_restart_lost_before_its_welcome_asks_again() {
    let dir = TempDirectory::new("mosh-contact-joining-lost");
    let (net, mut owner, mut opener, _) = accepted(&dir);
    // The opener joins, but its KeyPackage never leaves before the restart.
    net.refuse_publishes(&opener.peer, true);
    opener.runtime.service();
    let lost = chats(&mut opener);
    assert_eq!(lost.len(), 1);
    let mut opener = restarted(&net, opener);
    net.refuse_publishes(&opener.peer, false);
    assert!(chats(&mut opener).is_empty());
    assert_eq!(requests(&mut opener)[0].chat_session_id, None);

    service(&mut [&mut owner, &mut opener]);
    assert_eq!(joined_chat(&mut opener), lost[0]);
}
