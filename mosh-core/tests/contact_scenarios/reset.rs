//! Resetting a contact address over real Moss anonymous rooms (ADR 0056,
//! "Reset"). One scenario covers the chat started before the reset, the
//! request still undecided at the reset, the opener of the old link and an
//! owner restart, so setup, attack and control stay together as ADR 0056
//! allows.
//!
//! Nothing after the restart depends on a guest that reached the owner
//! before it: over Moss such a guest does not look for the restarted host
//! again within the observation budget (see the scenario file's header). A
//! request still undecided across a restart is covered on the memory network
//! (`a_request_received_before_a_reset_can_be_accepted_after_a_restart`).
use super::contact_support::*;
use super::link_support::{isolated_network_scenario, Peer};

/// An opener whose request reached the owner and holds one text.
fn requested(owner: &mut Peer, link: &str, name: &str) -> Peer {
    let mut opener = installation();
    let request = open(&mut opener, link, name);
    write(&mut opener, &request, &format!("Привет от {name}"));
    eventually("the request reaches the owner", || {
        requests(owner)
            .iter()
            .any(|request| request["name"] == name)
    });
    opener
}

/// Accepts `name`'s request and waits until `opener` is in the chat.
fn accept_into_chat(owner: &mut Peer, opener: &mut Peer, name: &str) -> String {
    let request = requests(owner)
        .into_iter()
        .find(|request| request["name"] == name)
        .expect("the request is pending");
    accept(owner, &request["request_id"]);
    eventually("the opener joins its chat", || {
        sessions(opener).len() == 1 && requests(opener).is_empty()
    });
    sessions(opener)[0]["session_id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn exchange(owner: &mut Peer, opener: &mut Peer, chat: &str, when: &str) {
    let reply = format!("Аня {when}");
    let answer = format!("Боря {when}");
    send(owner, chat, &reply);
    send(opener, chat, &answer);
    eventually("the chat carries texts both ways", || {
        has_text(opener, chat, &reply) && has_text(owner, chat, &answer)
    });
}

#[test]
fn a_reset_address_admits_no_one_new_while_its_chats_and_requests_go_on() {
    let _network = isolated_network_scenario();
    let _core = core();
    let mut owner = installation();
    let old = address(&mut owner, "Аня");
    let mut chatting = requested(&mut owner, &old, "Боря");
    let chat = accept_into_chat(&mut owner, &mut chatting, "Боря");
    let mut waiting = requested(&mut owner, &old, "Вера");

    let new = reset(&mut owner);
    assert_ne!(new, old);
    assert_eq!(address(&mut owner, "Аня"), new);
    let mut late = installation();
    let late_request = open(&mut late, &old, "Гоша");
    exchange(&mut owner, &mut chatting, &chat, "после сброса");
    accept_into_chat(&mut owner, &mut waiting, "Вера");

    owner.restart();
    assert_eq!(address(&mut owner, "Аня"), new, "the new address survives");
    let _fresh = requested(&mut owner, &new, "Даша");
    let names: Vec<_> = requests(&mut owner)
        .iter()
        .map(|request| request["name"].clone())
        .collect();
    assert_eq!(names, ["Даша"], "the old link admitted no one new");
    let sent = requests(&mut late);
    assert_eq!(sent[0]["request_id"], late_request.as_str());
    assert_eq!(sent[0]["status"], "sending", "{sent:?}");
    exchange(&mut owner, &mut chatting, &chat, "после перезапуска");
}
