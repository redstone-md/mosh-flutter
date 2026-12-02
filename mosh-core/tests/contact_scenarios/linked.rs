//! One contact address across an account's linked devices over real Moss
//! (ADR 0056, "The address belongs to the account"). Each scenario keeps
//! setup, attack and control together, as ADR 0056 allows.
use super::contact_support::linked::pair;
use super::contact_support::*;
use super::link_support::{isolated_network_scenario, Peer};
use serde_json::json;

/// The link `peer` shows, or `None` while it still fetches the address
/// from its linked device.
fn shown(peer: &mut Peer) -> Option<String> {
    peer.ask(json!({"action":"address", "name":"Аня"}))
        .as_str()
        .map(str::to_string)
}

fn shows(peer: &mut Peer, link: &str) -> bool {
    shown(peer).as_deref() == Some(link)
}

/// Two linked devices of one account, both showing `first`'s address.
fn linked_owner() -> (Peer, Peer, String) {
    let mut first = linked_installation();
    let mut second = linked_installation();
    pair(&mut first, &mut second);
    let link = address(&mut first, "Аня");
    eventually("the linked device shows the same link", || {
        shows(&mut second, &link)
    });
    (first, second, link)
}

fn names(peer: &mut Peer) -> Vec<String> {
    requests(peer)
        .iter()
        .map(|request| request["name"].as_str().unwrap().to_string())
        .collect()
}

fn texts_of(peer: &mut Peer, name: &str) -> usize {
    requests(peer)
        .iter()
        .find(|request| request["name"] == name)
        .map_or(0, |request| request["messages"].as_array().unwrap().len())
}

fn has_chat(peer: &mut Peer, chat: &str) -> bool {
    sessions(peer)
        .iter()
        .any(|session| session["session_id"] == chat)
}

/// A request reaches whichever device is online and shows on both with its
/// text. Accept pressed on both at once gives the opener one chat, and the
/// chat reaches both devices with that text. A Block on the chat closes it
/// on both.
#[test]
fn linked_devices_share_one_address_its_requests_and_one_accepted_chat() {
    let _network = isolated_network_scenario();
    let _core = core();
    let (mut first, mut second, link) = linked_owner();
    second.restart();
    assert_eq!(shown(&mut second).as_deref(), Some(link.as_str()));

    first.stop();
    let mut opener = installation();
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    eventually("the online device stores the request and its text", || {
        texts_of(&mut second, "Боря") == 1
    });
    first.restart();
    eventually("the request with its text reaches the other device", || {
        texts_of(&mut first, "Боря") == 1
    });

    let pending = requests(&mut first);
    for owner in [&mut first, &mut second] {
        let accepted = accept(owner, &pending[0]["request_id"]);
        assert_eq!(accepted["status"], "accepting", "{accepted}");
    }
    let mut named = None;
    eventually("the opener's request names the chat it joined", || {
        named = requests(&mut opener)[0]["chat_session_id"]
            .as_str()
            .map(str::to_string);
        named.is_some()
    });
    let chat = named.unwrap();
    eventually("the chat is on both owner devices", || {
        has_chat(&mut first, &chat) && has_chat(&mut second, &chat)
    });
    eventually(
        "the text written before Accept is in the chat on both",
        || has_text(&mut first, &chat, "Привет") && has_text(&mut second, &chat, "Привет"),
    );
    eventually("both owner devices retire the request", || {
        requests(&mut first).is_empty() && requests(&mut second).is_empty()
    });
    assert_eq!(sessions(&mut opener).len(), 1, "exactly one chat");
    assert!(requests(&mut opener).is_empty());
    send(&mut opener, &chat, "Обоим");
    eventually("both owner devices read the chat", || {
        has_text(&mut first, &chat, "Обоим") && has_text(&mut second, &chat, "Обоим")
    });

    block_chat(&mut second, &chat);
    eventually("a Block on one device closes the chat on the other", || {
        !has_chat(&mut first, &chat)
    });
}

/// Delete on one device and Block on the other hold on both, and a reset on
/// the linked device replaces the link on both. Afterwards only a new
/// opener's request arrives: not the blocked one asking again, nor anyone
/// through the old link.
#[test]
fn decisions_and_a_reset_on_either_device_hold_on_both() {
    let _network = isolated_network_scenario();
    let _core = core();
    let (mut first, mut second, link) = linked_owner();
    let mut deleted = installation();
    let mut blocked = installation();
    open(&mut deleted, &link, "Гена");
    let spam = open(&mut blocked, &link, "Вера");
    eventually("both requests reach both devices", || {
        names(&mut first).len() == 2 && names(&mut second).len() == 2
    });
    for (device, decision, name) in [
        (&mut first, "delete", "Гена"),
        (&mut second, "block", "Вера"),
    ] {
        let request = requests(device)
            .into_iter()
            .find(|request| request["name"] == name)
            .unwrap();
        decide(device, decision, request["request_id"].as_str().unwrap());
    }
    eventually("each decision holds on the other device", || {
        names(&mut first).is_empty() && names(&mut second).is_empty()
    });

    let reset = reset(&mut second);
    assert_ne!(reset, link);
    eventually("the reset reaches the other device", || {
        shows(&mut first, &reset)
    });
    let mut stale = installation();
    open(&mut stale, &link, "Старый");
    decide(&mut blocked, "delete", &spam);
    open(&mut blocked, &reset, "Вера");
    let mut later = installation();
    open(&mut later, &reset, "Дина");
    eventually("the later opener's request reaches both devices", || {
        names(&mut first) == ["Дина"] && names(&mut second) == ["Дина"]
    });
    assert_eq!(requests(&mut stale)[0]["status"], "sending");
    assert_eq!(requests(&mut blocked)[0]["status"], "sending");
}
