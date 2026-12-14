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

/// The opener's saved request, to look at what it keeps for its join.
fn saved_request(opener: &mut Installation) -> crate::contact_address::OutgoingRequest {
    let book = opener.runtime.contact_book().unwrap();
    let request = book.sent.outgoing().next().cloned();
    request.unwrap()
}

// Regression: a phone that restarted before the owner's Welcome lost the
// chat, had to reach the owner's address and be invited again, and never
// finished while it kept restarting. The join now goes on by itself with
// the KeyPackage it had, which the owner answers with the Welcome it kept.
#[test]
fn a_join_a_restart_interrupted_before_its_welcome_goes_on_by_itself() {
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

    // The owner is not heard from: no new invitation brings the chat back.
    opener.runtime.service();
    assert_eq!(chats(&mut opener), lost, "the join is taken up again");

    service(&mut [&mut owner, &mut opener]);
    assert!(
        saved_request(&mut opener).join.is_none(),
        "a saved chat needs its join material no longer"
    );
    assert_eq!(joined_chat(&mut opener), lost[0]);
}

// A join whose saved material does not restore falls back to asking the
// owner again, as every join did before.
#[test]
fn a_lost_join_that_cannot_go_on_asks_the_owner_again() {
    let dir = TempDirectory::new("mosh-contact-joining-unreadable");
    let Accepted {
        net,
        mut owner,
        mut opener,
        ..
    } = accepted(&dir);
    net.refuse_publishes(&opener.peer, true);
    opener.runtime.service();
    let lost = chats(&mut opener);
    let mut broken = saved_request(&mut opener);
    broken.join.as_mut().unwrap().recovery.provider_snapshot = b"not a snapshot".to_vec();
    (opener.runtime.contact_book().unwrap().sent)
        .save_outgoing(broken)
        .unwrap();
    let mut opener = restarted(&net, opener);
    net.refuse_publishes(&opener.peer, false);

    opener.runtime.service();
    assert!(chats(&mut opener).is_empty());
    assert_eq!(requests(&mut opener)[0].chat_session_id, None);

    service(&mut [&mut owner, &mut opener]);
    assert_eq!(joined_chat(&mut opener), lost[0]);
}
