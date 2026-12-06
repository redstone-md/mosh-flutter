//! Message requests between independent runtimes on the memory network,
//! driven through the public API only.
use super::super::tests::temp_store;
use super::*;
use crate::contact_address::{ContactOpened, ContactRequestStatus};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

pub(super) struct Installation {
    pub runtime: PrivateDmRuntime,
    pub peer: String,
    pub store: Arc<Persistence>,
    seed: u8,
}

pub(super) fn installation(net: &Arc<MemoryNet>, dir: &TempDirectory, seed: u8) -> Installation {
    let store = Arc::new(
        Persistence::open_with_dek(&dir.path().join(format!("store-{seed}")), [seed; 32]).unwrap(),
    );
    restart(net, seed, store)
}

impl Installation {
    pub(super) fn new(
        runtime: PrivateDmRuntime,
        peer: String,
        store: Arc<Persistence>,
        seed: u8,
    ) -> Self {
        Self {
            runtime,
            peer,
            store,
            seed,
        }
    }
}

pub(super) fn restart(net: &Arc<MemoryNet>, seed: u8, store: Arc<Persistence>) -> Installation {
    let endpoint = net.authenticated_endpoint(&SigningKey::from_bytes(&[seed; 32]));
    let peer = endpoint.local_account().unwrap().into_string();
    let mut runtime = PrivateDmRuntime::with_transport(endpoint, temp_store(), Some(store.clone()));
    runtime.rehydrate();
    Installation::new(runtime, peer, store, seed)
}

/// Stops `installation`'s process and starts it again from its store, with
/// whatever it had in flight lost.
pub(super) fn restarted(net: &Arc<MemoryNet>, installation: Installation) -> Installation {
    net.take_offline(&installation.peer);
    let Installation { seed, store, .. } = installation;
    restart(net, seed, store)
}

pub(super) fn service(installations: &mut [&mut Installation]) {
    for _ in 0..6 {
        for installation in installations.iter_mut() {
            installation.runtime.service();
        }
    }
}

pub(super) fn open(opener: &mut Installation, link: &str, name: &str) -> String {
    match opener
        .runtime
        .open_contact_address(link, name, false)
        .unwrap()
    {
        ContactOpened::Request(request) => request.request_id,
        ContactOpened::Chat(id) => panic!("expected a request, got chat {id}"),
    }
}

pub(super) fn requests(
    installation: &mut Installation,
) -> Vec<crate::contact_address::ContactRequestSnapshot> {
    installation.runtime.list_contact_requests().unwrap()
}

/// The chat an opener's request became: every read names it, so a read the
/// app loses costs nothing, until the app dismisses the request. The chat
/// is the opener's only one.
pub(super) fn joined_chat(opener: &mut Installation) -> String {
    let sent = requests(opener);
    assert_eq!(sent.len(), 1);
    let chat = sent[0]
        .chat_session_id
        .clone()
        .expect("the request names its chat");
    assert_eq!(requests(opener), sent, "a read retires nothing");
    for _ in 0..2 {
        opener
            .runtime
            .dismiss_joined_contact_request(&sent[0].request_id)
            .unwrap();
        assert!(requests(opener).is_empty(), "dismissed, and again");
    }
    let held = opener.runtime.list_sessions().unwrap().sessions;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].session_id, chat);
    chat
}

pub(super) fn bodies(
    installation: &mut Installation,
    session: &str,
) -> Vec<(String, String, Option<String>)> {
    installation
        .runtime
        .poll_session(session)
        .unwrap()
        .messages
        .iter()
        .filter(|message| message.call_event.is_none())
        .map(|message| {
            (
                message.from_device.clone(),
                message.body.clone(),
                message.message_id.clone(),
            )
        })
        .collect()
}

#[test]
fn a_request_and_its_texts_reach_the_owner_and_are_acknowledged() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-request");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    opener
        .runtime
        .send_contact_request_text(&request, "Привет".into())
        .unwrap();
    opener
        .runtime
        .send_contact_request_text(&request, "Это Боря".into())
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    let received = requests(&mut owner);
    assert_eq!(received.len(), 1);
    assert!(received[0].incoming);
    assert_eq!(received[0].name, "Боря");
    assert_eq!(received[0].status, ContactRequestStatus::Pending);
    let texts: Vec<_> = received[0]
        .messages
        .iter()
        .map(|m| m.body.as_str())
        .collect();
    assert_eq!(texts, ["Привет", "Это Боря"]);
    let sent = requests(&mut opener);
    assert_eq!(sent[0].name, "Аня");
    assert_eq!(sent[0].status, ContactRequestStatus::Delivered);
    assert!(owner.runtime.list_sessions().unwrap().sessions.is_empty());
    assert!(owner.runtime.list_pending_invites().unwrap().is_empty());
}

/// An owner and two openers, Боря and Вера, whose requests with one text
/// each the owner accepted, served until both joined.
struct Accepted {
    net: Arc<MemoryNet>,
    _dir: TempDirectory,
    link: String,
    owner: Installation,
    first: Installation,
    second: Installation,
}

fn two_accepted_requests(name: &str) -> Accepted {
    let net = MemoryNet::new();
    let dir = TempDirectory::new(name);
    let mut owner = installation(&net, &dir, 1);
    let mut first = installation(&net, &dir, 2);
    let mut second = installation(&net, &dir, 3);
    for opener in [&first, &second] {
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    }
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    for (opener, name, body) in [
        (&mut first, "Боря", "от Бори"),
        (&mut second, "Вера", "от Веры"),
    ] {
        let request = open(opener, &link, name);
        opener
            .runtime
            .send_contact_request_text(&request, body.into())
            .unwrap();
    }
    service(&mut [&mut owner, &mut first, &mut second]);
    let pending = requests(&mut owner);
    assert_eq!(pending.len(), 2);
    for request in &pending {
        owner
            .runtime
            .accept_contact_request(&request.request_id)
            .unwrap();
    }
    assert!(owner.runtime.list_pending_invites().unwrap().is_empty());
    for _ in 0..2 {
        service(&mut [&mut owner, &mut first, &mut second]);
    }
    Accepted {
        net,
        _dir: dir,
        link,
        owner,
        first,
        second,
    }
}

#[test]
fn accept_turns_each_request_into_its_own_chat_with_the_request_texts() {
    let Accepted {
        net,
        link,
        mut owner,
        mut first,
        mut second,
        ..
    } = two_accepted_requests("mosh-contact-accept");
    assert!(requests(&mut owner).is_empty());
    let room = crate::contact_address::ContactLink::parse(&link)
        .unwrap()
        .route()
        .room();
    assert!(net.on_contact_route(&owner.peer, &room));
    assert!(!net.on_contact_route(&first.peer, &room));
    assert!(!net.on_contact_route(&second.peer, &room));
    let chats = owner.runtime.list_sessions().unwrap().sessions;
    assert_eq!(chats.len(), 2);
    assert_ne!(chats[0].fingerprint, chats[1].fingerprint);
    for (opener, name, body) in [
        (&mut first, "Боря", "от Бори"),
        (&mut second, "Вера", "от Веры"),
    ] {
        let id = joined_chat(opener);
        let theirs = bodies(&mut owner, &id);
        assert_eq!(theirs.len(), 1);
        assert_eq!((theirs[0].0.as_str(), theirs[0].1.as_str()), (name, body));
        assert_eq!(theirs, bodies(opener, &id));
    }
}

#[test]
fn each_accepted_chat_carries_messages_both_ways_and_only_its_own() {
    let Accepted {
        mut owner,
        mut first,
        mut second,
        ..
    } = two_accepted_requests("mosh-contact-accept-talk");
    for (opener, name) in [(&mut first, "Боря"), (&mut second, "Вера")] {
        let id = joined_chat(opener);
        owner
            .runtime
            .send_message(&id, format!("ответ {name}"))
            .unwrap();
        opener.runtime.send_message(&id, "спасибо".into()).unwrap();
    }
    service(&mut [&mut owner, &mut first, &mut second]);
    for (opener, name) in [(&mut first, "Боря"), (&mut second, "Вера")] {
        let id = opener.runtime.list_sessions().unwrap().sessions[0]
            .session_id
            .clone();
        let answers: Vec<String> = bodies(opener, &id)
            .into_iter()
            .map(|(_, body, _)| body)
            .filter(|body| body.starts_with("ответ"))
            .collect();
        assert_eq!(answers, [format!("ответ {name}")], "only its own chat");
        assert!(bodies(&mut owner, &id)
            .iter()
            .any(|(_, body, _)| body == "спасибо"));
    }
}

#[test]
fn reopening_returns_the_request_or_the_chat_and_the_own_address_is_refused() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-reopen");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    assert_eq!(
        owner.runtime.open_contact_address(&link, "Аня", false),
        Err(ContactAddressError::OwnAddress)
    );
    let request = open(&mut opener, &link, "Боря");
    assert_eq!(open(&mut opener, &link, "Боря"), request);
    assert_eq!(
        opener
            .runtime
            .open_contact_address("mosh://contact/AAAA", "Боря", false),
        Err(ContactAddressError::InvalidLink)
    );
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    service(&mut [&mut owner, &mut opener]);
    let chat = opener.runtime.list_sessions().unwrap().sessions[0]
        .session_id
        .clone();
    assert_eq!(
        opener
            .runtime
            .open_contact_address(&link, "Боря", false)
            .unwrap(),
        ContactOpened::Chat(chat)
    );
}

#[test]
fn without_contact_routes_the_address_is_unavailable() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-unavailable");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    net.refuse_contact_routes(&opener.peer);
    assert_eq!(
        opener.runtime.open_contact_address(&link, "Боря", false),
        Err(ContactAddressError::Unavailable)
    );
    net.refuse_contact_routes(&owner.peer);
    let mut restarted = restart(&net, 1, owner.store.clone());
    drop(owner);
    assert_eq!(
        restarted.runtime.ensure_contact_address("Аня"),
        Err(ContactAddressError::Unavailable)
    );
}

#[test]
fn a_restarted_owner_hosts_the_same_address_and_keeps_its_requests() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-restart");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let store = owner.store.clone();
    drop(owner);
    let mut owner = restart(&net, 1, store);
    opener
        .runtime
        .send_contact_request_text(&request, "после перезапуска".into())
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    let pending = requests(&mut owner);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].messages[0].body, "после перезапуска");
    owner
        .runtime
        .accept_contact_request(&pending[0].request_id)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    assert_eq!(opener.runtime.list_sessions().unwrap().sessions.len(), 1);
    assert_eq!(owner.runtime.ensure_contact_address("Аня").unwrap(), link);
}

#[test]
fn an_invitation_the_opener_missed_is_repeated_until_it_joins() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-invite-repeat");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut opener, &link, "Боря");
    service(&mut [&mut owner, &mut opener]);
    let request = requests(&mut owner)[0].request_id.clone();

    net.refuse_publishes(&owner.peer, true);
    owner.runtime.accept_contact_request(&request).unwrap();
    let now = now_ms();
    for installation in [&mut owner, &mut opener] {
        installation.runtime.drain_inbound_at(now);
    }
    assert!(opener.runtime.list_sessions().unwrap().sessions.is_empty());

    net.refuse_publishes(&owner.peer, false);
    for _ in 0..6 {
        for installation in [&mut owner, &mut opener] {
            installation.runtime.drain_inbound_at(now + 2_500);
        }
    }
    joined_chat(&mut opener);
}

#[path = "reset_tests.rs"]
mod reset;
