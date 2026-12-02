//! Contact address requests between independent installations over real
//! Moss anonymous rooms and OpenMLS (ADR 0056). Each scenario keeps setup,
//! attack and control together as ADR 0056 allows; the first one's phases
//! are the functions below it.
//!
//! The owner restarts before openers exist, after the chats exist, and
//! with a request still pending; either side may be offline while the other
//! sends or accepts.
mod contact_support;
#[allow(
    dead_code,
    reason = "Reuse the independent-process harness without its device-link scenarios."
)]
mod link_support;
#[path = "contact_scenarios/linked.rs"]
mod linked;
#[path = "contact_scenarios/reset.rs"]
mod reset;

use contact_support::*;
use link_support::{isolated_network_scenario, Peer};
use std::time::Duration;

/// An opener and the first text it writes before Accept.
struct Opener {
    peer: Peer,
    name: &'static str,
    first_text: &'static str,
}

#[test]
fn two_openers_become_two_independent_chats_that_keep_their_request_texts() {
    let _network = isolated_network_scenario();
    let _core = core();
    let mut owner = installation();
    let link = address(&mut owner, "Аня");
    owner.restart();
    assert_eq!(
        address(&mut owner, "Аня"),
        link,
        "the address survives restart"
    );
    let mut openers =
        [("Боря", "Привет от Бори"), ("Вера", "Привет от Веры")].map(|(name, first_text)| Opener {
            peer: installation(),
            name,
            first_text,
        });

    send_requests(&mut owner, &mut openers, &link);
    let pending = requests(&mut owner);
    for request in &pending {
        let accepted = accept(&mut owner, &request["request_id"]);
        assert_eq!(accepted["status"], "accepting", "{accepted}");
    }
    let chats = openers
        .each_mut()
        .map(|opener| join_chat(&mut owner, opener));
    assert_ne!(chats[0], chats[1]);
    for (opener, chat) in openers.iter_mut().zip(&chats) {
        talk_both_ways(&mut owner, opener, chat);
    }
    assert!(requests(&mut owner).is_empty());
    let fingerprints: Vec<_> = sessions(&mut owner)
        .iter()
        .map(|chat| chat["fingerprint"].clone())
        .collect();
    assert_eq!(fingerprints.len(), 2);
    assert_ne!(fingerprints[0], fingerprints[1], "independent MLS groups");

    owner.restart();
    for (opener, chat) in openers.iter().zip(&chats) {
        assert!(has_text(&mut owner, chat, opener.first_text));
    }
}

/// Both openers write before Accept, and the owner stores both requests.
/// The route stays in anonymous rooms: neither the owner's nor an opener's
/// own node ever joins it as a plain room.
fn send_requests(owner: &mut Peer, openers: &mut [Opener; 2], link: &str) {
    for opener in openers.iter_mut() {
        let request = open(&mut opener.peer, link, opener.name);
        write(&mut opener.peer, &request, opener.first_text);
        assert_eq!(open(&mut opener.peer, link, opener.name), request);
    }
    eventually("both requests reach the owner with their texts", || {
        let received = requests(owner);
        received.len() == 2
            && received
                .iter()
                .all(|request| request["messages"].as_array().unwrap().len() == 1)
    });
    assert!(!on_a_route(&node_channels(owner)));
    for opener in openers.iter_mut() {
        eventually("the opener sees its request delivered", || {
            requests(&mut opener.peer)[0]["status"] == "delivered"
        });
        assert!(sessions(&mut opener.peer).is_empty());
        assert!(!on_a_route(&node_channels(&mut opener.peer)));
    }
}

/// The opener joins the chat its request became, which holds the request
/// text with the same id, author and time on both sides. The request names
/// that chat in the first read after the join, then leaves.
fn join_chat(owner: &mut Peer, opener: &mut Opener) -> String {
    let mut named = None;
    eventually("the opener's request names the chat it joined", || {
        named = requests(&mut opener.peer)[0]["chat_session_id"]
            .as_str()
            .map(str::to_string);
        named.is_some()
    });
    let chat = named.unwrap();
    assert!(requests(&mut opener.peer).is_empty());
    assert_eq!(sessions(&mut opener.peer)[0]["session_id"], chat.as_str());
    eventually("the owner's side holds the request text", || {
        has_text(owner, &chat, opener.first_text)
    });
    let imported = texts(owner, &chat);
    assert_eq!(imported, texts(&mut opener.peer, &chat));
    assert_eq!(imported[0].0, opener.name);
    assert_ne!(imported[0].3, 0, "the original send time is kept");
    chat
}

/// Texts flow both ways after Accept, and the opener has only its own chat.
fn talk_both_ways(owner: &mut Peer, opener: &mut Opener, chat: &str) {
    let reply = format!("Ответ для {}", opener.name);
    let answer = format!("{} пишет после Accept", opener.name);
    send(owner, chat, &reply);
    send(&mut opener.peer, chat, &answer);
    eventually("texts flow both ways", || {
        has_text(&mut opener.peer, chat, &reply) && has_text(owner, chat, &answer)
    });
    assert_eq!(sessions(&mut opener.peer).len(), 1);
    let channels = node_channels(&mut opener.peer);
    assert!(!channels.is_empty(), "the chat's channels are listed");
    assert!(!on_a_route(&channels), "the opener left the route");
}

/// Both sides offline in turn: a request written while the owner is offline
/// survives the opener's restart and arrives when the owner comes online,
/// and an Accept made while the opener is offline becomes the chat when the
/// opener returns. Nothing arrives twice.
#[test]
fn a_request_and_its_accept_wait_for_the_other_side_to_come_online() {
    let _network = isolated_network_scenario();
    let _core = core();
    let mut owner = installation();
    let link = address(&mut owner, "Аня");
    owner.stop();
    let mut opener = Opener {
        peer: installation(),
        name: "Боря",
        first_text: "Пока тебя нет",
    };
    let request = open(&mut opener.peer, &link, opener.name);
    write(&mut opener.peer, &request, opener.first_text);
    assert_eq!(requests(&mut opener.peer)[0]["status"], "sending");
    opener.peer.restart();
    let sent = requests(&mut opener.peer);
    assert_eq!(sent[0]["status"], "sending");
    assert_eq!(sent[0]["messages"].as_array().unwrap().len(), 1);

    owner.restart();
    eventually("the request reaches the owner once it is online", || {
        requests(&mut owner).len() == 1
    });
    eventually("the opener sees its request delivered", || {
        requests(&mut opener.peer)[0]["status"] == "delivered"
    });
    let received = requests(&mut owner);
    assert_eq!(received[0]["messages"].as_array().unwrap().len(), 1);

    opener.peer.stop();
    let accepted = accept(&mut owner, &received[0]["request_id"]);
    assert_eq!(accepted["status"], "accepting", "{accepted}");
    opener.peer.restart();
    let chat = join_chat(&mut owner, &mut opener);
    eventually("the owner's request retires into the chat", || {
        requests(&mut owner).is_empty()
    });
    for side in [&mut owner, &mut opener.peer] {
        assert_eq!(texts(side, &chat).len(), 1, "the text arrives once");
    }
}

/// An owner that restarts while a request waits for its decision keeps the
/// request, and an opener that already reached it finds it again without
/// waiting out the 90 s record TTL: a text written after the restart
/// arrives within 30 s, and Accept still leads to the chat.
#[test]
fn an_owner_restart_keeps_a_pending_request_reachable() {
    let _network = isolated_network_scenario();
    let _core = core();
    let mut owner = installation();
    let link = address(&mut owner, "Аня");
    let mut opener = Opener {
        peer: installation(),
        name: "Боря",
        first_text: "До перезапуска",
    };
    let request = open(&mut opener.peer, &link, opener.name);
    write(&mut opener.peer, &request, opener.first_text);
    eventually("the opener sees its request delivered", || {
        requests(&mut opener.peer)[0]["status"] == "delivered"
    });

    owner.restart();
    write(&mut opener.peer, &request, "После перезапуска");
    // test-policy: timeout MOSH-163 -- the opener must find the restarted host well before Moss's 90 s record TTL; this bound is the contract under test
    let restart_bound = Duration::from_secs(30);
    eventually_within(
        "the text written after the restart arrives",
        restart_bound,
        || {
            requests(&mut owner)
                .first()
                .is_some_and(|request| request["messages"].as_array().unwrap().len() == 2)
        },
    );
    let received = requests(&mut owner);
    accept(&mut owner, &received[0]["request_id"]);
    let chat = join_chat(&mut owner, &mut opener);
    assert_eq!(texts(&mut owner, &chat).len(), 2);
}

/// Delete and Block survive an owner restart. The openers restart after
/// the owner and re-send their old requests on the way back; the blocked
/// one also asks again with a new request. A later opener's request is the
/// only one the owner stores, so all of those were dropped. The deleted
/// opener may then ask again, and that new request arrives.
#[test]
fn deleted_and_blocked_requests_stay_out_after_the_owner_restarts() {
    let _network = isolated_network_scenario();
    let _core = core();
    let mut owner = installation();
    let link = address(&mut owner, "Аня");
    let mut deleted = installation();
    let mut blocked = installation();
    let first = open(&mut deleted, &link, "Боря");
    let spam = open(&mut blocked, &link, "Вера");
    eventually("both requests reach the owner", || {
        requests(&mut owner).len() == 2
    });
    for request in requests(&mut owner) {
        let decision = if request["name"] == "Боря" {
            "delete"
        } else {
            "block"
        };
        decide(
            &mut owner,
            decision,
            request["request_id"].as_str().unwrap(),
        );
    }
    assert!(requests(&mut owner).is_empty());

    owner.restart();
    assert!(requests(&mut owner).is_empty(), "decisions survive restart");
    deleted.restart();
    blocked.restart();
    decide(&mut blocked, "delete", &spam);
    let again = open(&mut blocked, &link, "Вера");
    write(&mut blocked, &again, "Это снова я");
    let mut later = installation();
    open(&mut later, &link, "Гена");
    eventually("the later opener's request arrives", || {
        requests(&mut owner)
            .iter()
            .any(|request| request["name"] == "Гена")
    });
    let names: Vec<_> = requests(&mut owner)
        .iter()
        .map(|request| request["name"].clone())
        .collect();
    assert_eq!(names, ["Гена"], "repeats of decided requests are dropped");
    assert_eq!(requests(&mut blocked)[0]["status"], "sending");

    decide(&mut deleted, "delete", &first);
    open(&mut deleted, &link, "Боря");
    eventually("the deleted opener may ask again", || {
        requests(&mut owner)
            .iter()
            .any(|request| request["name"] == "Боря" && request["request_id"] != first.as_str())
    });
}

#[test]
// test-policy: skip MOSH-160 -- a subprocess entry point the scenario launches, never a test of its own
#[ignore = "worker launched by the contact address scenarios"]
fn contact_installation_process() {
    contact_support::worker::installation();
}

#[test]
// test-policy: skip MOSH-160 -- a subprocess entry point the scenario launches, never a test of its own
#[ignore = "worker launched by the contact address scenarios"]
fn contact_core_process() {
    contact_support::worker::core();
}

#[test]
// test-policy: skip MOSH-165 -- a subprocess entry point the scenario launches, never a test of its own
#[ignore = "worker launched by the linked-device contact scenarios"]
fn contact_linked_process() {
    contact_support::linked::installation();
}
