//! Contact addresses between independent installations on the public
//! bridge facade (ADR 0056).
//!
//! A request reaches the owner only through the address's .onion (ADR
//! 0058). Scenarios run Tor on its loopback stand-in
//! (`MOSH_TEST_TOR=loopback`), where every .onion is a loopback listener of
//! the process that hosts it; the live network is `tor_dm`'s.
#[allow(
    dead_code,
    reason = "Contact scenarios use the linking subset of the shared process harness"
)]
mod link_support;
#[path = "contact_scenarios/reset.rs"]
mod reset;
#[path = "contact_scenarios/support.rs"]
mod support;

use link_support::{isolated_network_scenario, peer_process, Peer};
use serde_json::{json, Value};
use support::*;

#[test]
// test-policy: skip MOSH-160 -- a subprocess entry point the scenario launches, never a test of its own
#[ignore = "entry point spawned by independent-installation tests"]
fn independent_installation_process() {
    peer_process();
}

fn pair(original: &mut Peer, linked: &mut Peer) {
    let qr = original.ask(json!({"action":"qr"}));
    linked.ask(json!({"action":"import","argument":qr["qr_uri"],"name":"Linked desktop"}));
    original.wait_phase("AwaitingApproval");
    let code = linked.wait_phase("AwaitingConfirmation")["confirmation_code"].clone();
    original.ask(json!({"action":"approve","argument":code}));
    original.wait_phase("Linked");
    linked.wait_phase("Linked");
}

fn shown(peer: &mut Peer) -> Value {
    peer.ask(json!({"action":"contact_address","name":OWNER}))
}

/// The link a device just paired shows, once it heard its new sibling's
/// book: until then it answers `Syncing`, the first device too.
fn linked_address(peer: &mut Peer) -> String {
    let shown = peer.wait_reply(
        "an answer past syncing",
        json!({"action":"contact_address","name":OWNER}),
        |shown| shown["error"] != "Syncing",
    );
    shown["link"]
        .as_str()
        .expect("a link past syncing")
        .to_string()
}

/// Waits until `peer` shows `link`. A linked device answers `Syncing`
/// while it still fetches the address from its sibling.
fn shows(peer: &mut Peer, link: &Value) {
    peer.wait_reply(
        "the account's link",
        json!({"action":"contact_address","name":OWNER}),
        |shown| &shown["link"] == link,
    );
}

/// The address belongs to the account: a linked device shows the link the
/// first one made, keeps it through its restart, and a reset on either
/// device replaces the link on both, for good.
#[test]
fn linked_devices_show_one_contact_address_through_a_restart_and_a_reset() {
    let _network = isolated_network_scenario();
    let mut first = Peer::new_api();
    let mut second = Peer::new_api();
    pair(&mut first, &mut second);
    let link = json!(linked_address(&mut first));
    assert!(link.is_string(), "{link}");
    shows(&mut second, &link);

    second.restart();
    assert_eq!(shown(&mut second)["link"], link, "kept through a restart");

    let reset = second.ask(json!({"action":"contact_reset"}))["link"].clone();
    assert!(reset.is_string() && reset != link, "{reset}");
    shows(&mut first, &reset);
    first.restart();
    assert_eq!(shown(&mut first)["link"], reset, "the reset holds");
}

/// An owner hosts its address's .onion again after every restart: a
/// request reaches an owner that restarted before it, a text written after
/// the owner restarted with the request pending arrives too, and Accept
/// turns the request into a chat that holds both texts.
#[test]
fn a_request_reaches_the_restarted_owner_s_onion_and_so_does_its_next_text() {
    let _network = isolated_network_scenario();
    let mut owner = Peer::new_api();
    let link = address(&mut owner);
    owner.restart();
    assert_eq!(address(&mut owner), link, "the address survives a restart");

    let mut opener = Peer::new_api();
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "До перезапуска");
    wait_request(&mut owner, "Боря", 1);
    wait_delivered(&mut opener);

    owner.restart();
    write(&mut opener, &request, "После перезапуска");
    let pending = wait_request(&mut owner, "Боря", 2);

    decide(
        &mut owner,
        "contact_accept",
        pending["request_id"].as_str().unwrap(),
    );
    let chat = joined_chat(&mut opener);
    wait_texts(&mut owner, &chat, &["До перезапуска", "После перезапуска"]);
    send(&mut owner, &chat, "Ответ Ани");
    wait_texts(&mut opener, &chat, &["Ответ Ани"]);
}

/// A request reaches whichever device of the account is online: an
/// opener asks while the first device is off, the second stores the
/// request, and the first takes it after its restart and accepts it.
/// Returns both owner devices, the opener and the chat.
fn accepted_by_a_linked_owner() -> (Peer, Peer, Peer, String) {
    let mut first = Peer::new_api();
    let mut second = Peer::new_api();
    pair(&mut first, &mut second);
    let link = linked_address(&mut first);
    shows(&mut second, &json!(link));

    first.stop();
    let mut opener = Peer::new_api();
    let request = open(&mut opener, &link, "Боря");
    write(&mut opener, &request, "Привет");
    wait_request(&mut second, "Боря", 1);
    first.restart();
    let pending = wait_request(&mut first, "Боря", 1);
    decide(
        &mut first,
        "contact_accept",
        pending["request_id"].as_str().unwrap(),
    );
    let chat = joined_chat(&mut opener);
    (first, second, opener, chat)
}

/// The chat an Accept on one device makes reaches the account's other
/// device with the text written before Accept.
#[test]
fn the_accepted_chat_reaches_the_owner_s_other_device_with_its_first_text() {
    let _network = isolated_network_scenario();
    let (mut first, mut second, _opener, chat) = accepted_by_a_linked_owner();
    wait_texts(&mut first, &chat, &["Привет"]);
    wait_texts(&mut second, &chat, &["Привет"]);
}

/// After Accept the opener's texts reach both owner devices.
#[test]
fn the_opener_s_text_after_accept_reaches_the_owner_s_other_device() {
    let _network = isolated_network_scenario();
    let (mut first, mut second, mut opener, chat) = accepted_by_a_linked_owner();
    send(&mut opener, &chat, "Обоим");
    wait_texts(&mut second, &chat, &["Обоим"]);
    wait_texts(&mut first, &chat, &["Обоим"]);
}
