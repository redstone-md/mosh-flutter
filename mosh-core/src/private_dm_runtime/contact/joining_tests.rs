//! The opener's side of Accept on the memory network: its request names the
//! chat it became until the app dismisses it, so the app can open the chat
//! instead of losing the request.
use super::tests::{
    bodies, installation, joined_chat, open, requests, restarted, service, Installation,
};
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
struct Accepted {
    net: Arc<MemoryNet>,
    owner: Installation,
    opener: Installation,
    link: String,
    request: String,
}

fn accepted(dir: &TempDirectory) -> Accepted {
    let net = MemoryNet::new();
    let mut owner = installation(&net, dir, 1);
    let mut opener = installation(&net, dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    Accepted {
        net,
        owner,
        opener,
        link,
        request,
    }
}

#[test]
fn the_opener_request_names_its_chat_until_the_app_dismisses_it() {
    let dir = TempDirectory::new("mosh-contact-joining");
    let Accepted {
        mut owner,
        mut opener,
        link,
        ..
    } = accepted(&dir);
    let pending = requests(&mut opener);
    opener
        .runtime
        .dismiss_joined_contact_request(&pending[0].request_id)
        .unwrap();
    assert_eq!(requests(&mut opener), pending, "only a joined one goes");
    service(&mut [&mut owner, &mut opener]);

    let chat = joined_chat(&mut opener);
    assert_eq!(
        opener
            .runtime
            .open_contact_address(&link, "Боря", false)
            .unwrap(),
        ContactOpened::Chat(chat)
    );
}

#[test]
fn a_text_written_after_the_join_reaches_the_chat_once() {
    let dir = TempDirectory::new("mosh-contact-joining-text");
    let Accepted {
        mut owner,
        mut opener,
        request,
        ..
    } = accepted(&dir);
    service(&mut [&mut owner, &mut opener]);

    // The app has not read the requests since the join.
    opener
        .runtime
        .send_contact_request_text(&request, "уже в чате".into())
        .unwrap();
    service(&mut [&mut owner, &mut opener]);

    let chat = joined_chat(&mut opener);
    for side in [&mut owner, &mut opener] {
        let late: Vec<_> = bodies(side, &chat)
            .into_iter()
            .filter(|(_, body, _)| body == "уже в чате")
            .collect();
        assert_eq!(late.len(), 1);
    }
}

#[test]
fn a_repeated_invitation_joins_one_chat_whose_id_outlives_a_restart() {
    let dir = TempDirectory::new("mosh-contact-joining-restart");
    let Accepted {
        net,
        mut owner,
        mut opener,
        link,
        ..
    } = accepted(&dir);
    let room = ContactLink::parse(&link).unwrap().route().room();
    // The owner repeats the invitation before the opener reads the first.
    owner.runtime.drain_inbound_at(now_ms() + 2_500);
    opener.runtime.drain_inbound_at(now_ms() + 2_500);
    let chat = chats(&mut opener);
    assert_eq!(chat.len(), 1, "the second invitation joins nothing");
    service(&mut [&mut owner, &mut opener]);

    let mut opener = restarted(&net, opener);
    service(&mut [&mut owner, &mut opener]);
    assert!(!net.on_contact_route(&opener.peer, &room), "route rejoined");
    assert_eq!(joined_chat(&mut opener), chat[0]);
}

#[test]
fn a_join_a_restart_lost_before_its_welcome_asks_again() {
    let dir = TempDirectory::new("mosh-contact-joining-lost");
    let Accepted {
        net,
        mut owner,
        mut opener,
        ..
    } = accepted(&dir);
    // The opener joins, but its KeyPackage never leaves before the restart.
    net.refuse_publishes(&opener.peer, true);
    opener.runtime.service();
    let lost = chats(&mut opener);
    assert_eq!(lost.len(), 1);
    let mut opener = restarted(&net, opener);
    net.refuse_publishes(&opener.peer, false);
    assert!(chats(&mut opener).is_empty());
    assert_eq!(
        requests(&mut opener)[0].chat_session_id,
        None,
        "a chat this installation does not hold is not named"
    );

    service(&mut [&mut owner, &mut opener]);
    assert_eq!(joined_chat(&mut opener), lost[0]);
}

// The QR people show each other is the contact address: read with the
// camera, the chat it becomes is trusted with the direct path on both sides
// (MOSH-175). The owner trusts only the one-time secret its screen showed, so
// a link opened any other way stays untrusted on its side, and so does a
// second scan of the same QR (a photo of it). The opener trusts what its own
// camera read.
#[test]
fn a_contact_address_read_in_person_makes_a_chat_both_sides_trust() {
    // (what the opener holds, whether its camera read it, owner trusts)
    let cases = [
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ];
    for (from_screen, in_person, owner_trusts) in cases {
        let dir = TempDirectory::new("mosh-contact-in-person");
        let net = MemoryNet::new();
        let mut owner = installation(&net, &dir, 1);
        let mut opener = installation(&net, &dir, 2);
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
        let link = if from_screen {
            owner.runtime.contact_address_qr("Аня").unwrap()
        } else {
            owner.runtime.ensure_contact_address("Аня").unwrap()
        };
        let (opener_chat, owner_chat) = met(&mut owner, &mut opener, &link, in_person);

        assert_eq!(opener_chat, in_person, "{from_screen} {in_person}");
        assert_eq!(owner_chat, owner_trusts, "{from_screen} {in_person}");
    }
}

#[test]
fn a_photo_of_a_scanned_qr_does_not_make_the_owner_trust_its_holder() {
    let dir = TempDirectory::new("mosh-contact-replayed-qr");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let mut photographer = installation(&net, &dir, 3);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    net.link_both(&owner.peer, &photographer.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();

    assert_eq!(met(&mut owner, &mut opener, &qr, true), (true, true));
    assert_eq!(met(&mut owner, &mut photographer, &qr, true), (true, false));
}

/// The opener opens `link`, the owner accepts its request, and both hold the
/// chat: whether each side trusts it, opener first.
fn met(
    owner: &mut Installation,
    opener: &mut Installation,
    link: &str,
    in_person: bool,
) -> (bool, bool) {
    let name = opener.peer.clone();
    opener
        .runtime
        .open_contact_address(link, &name, in_person)
        .unwrap();
    service(&mut [&mut *owner, &mut *opener]);
    let incoming = requests(owner)
        .into_iter()
        .find(|request| request.name == name)
        .expect("the request arrived")
        .request_id;
    let accepted = owner.runtime.accept_contact_request(&incoming).unwrap();
    service(&mut [&mut *owner, &mut *opener]);
    let chat = joined_chat(opener);
    let owner_chat = accepted.chat_session_id.expect("accepted into a chat");
    (
        opener.runtime.poll_session(&chat).unwrap().trusted,
        owner.runtime.poll_session(&owner_chat).unwrap().trusted,
    )
}
