//! Contact address scenarios: independent installation processes, one
//! anonymous room core per scenario, real Moss and OpenMLS.
pub mod linked;
pub mod worker;
#[path = "../support/worker_process.rs"]
mod worker_process;

use crate::link_support::{use_anonymous_core, Peer, OBSERVATION_BUDGET};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Starts the scenario's core and pins it for every installation started
/// afterwards. The core lives as long as the returned process.
pub fn core() -> Peer {
    let core = Peer::new_with_worker("contact_core_process");
    use_anonymous_core(format!("127.0.0.1:{}", core.port));
    core
}

pub fn installation() -> Peer {
    Peer::new_with_worker("contact_installation_process")
}

/// An installation that can be linked to another as one account.
pub fn linked_installation() -> Peer {
    Peer::new_with_worker("contact_linked_process")
}

fn ok(reply: Value, what: &str) -> Value {
    assert!(reply["error"].is_null(), "{what} failed: {reply}");
    reply
}

pub fn address(peer: &mut Peer, name: &str) -> String {
    ok(
        peer.ask(json!({"action":"address", "name":name})),
        "address",
    )
    .as_str()
    .unwrap()
    .to_string()
}

/// Resets the address and returns its new link.
pub fn reset(peer: &mut Peer) -> String {
    ok(peer.ask(json!({"action":"reset"})), "reset")
        .as_str()
        .unwrap()
        .to_string()
}

/// Opens `link` and returns the request id it led to.
pub fn open(peer: &mut Peer, link: &str, name: &str) -> String {
    let opened = ok(
        peer.ask(json!({"action":"open", "link":link, "name":name})),
        "open",
    );
    opened["request"]["request_id"]
        .as_str()
        .unwrap()
        .to_string()
}

pub fn write(peer: &mut Peer, request: &str, body: &str) {
    ok(
        peer.ask(json!({"action":"text", "request":request, "body":body})),
        "request text",
    );
}

pub fn requests(peer: &mut Peer) -> Vec<Value> {
    ok(peer.ask(json!({"action":"requests"})), "requests")
        .as_array()
        .unwrap()
        .clone()
}

pub fn accept(peer: &mut Peer, request: &Value) -> Value {
    ok(
        peer.ask(json!({"action":"accept", "request":request})),
        "accept",
    )
}

/// Takes the owner's `decision`, "delete" or "block", on a request. An
/// opener's "delete" withdraws its own request.
pub fn decide(peer: &mut Peer, decision: &str, request: &str) {
    ok(
        peer.ask(json!({"action":decision, "request":request})),
        decision,
    );
}

/// Dismisses the opener's one request once it names its chat, as the app
/// does after opening the chat; the request is gone afterwards.
pub fn dismiss_joined(peer: &mut Peer) {
    let sent = requests(peer);
    assert!(sent[0]["chat_session_id"].is_string(), "{sent:?}");
    ok(
        peer.ask(json!({"action":"dismiss", "request":sent[0]["request_id"]})),
        "dismiss",
    );
    assert!(requests(peer).is_empty());
}

/// Blocks the counterpart of a personal chat, which closes it.
pub fn block_chat(peer: &mut Peer, session: &str) {
    ok(
        peer.ask(json!({"action":"block_chat", "session":session})),
        "block chat",
    );
}

pub fn sessions(peer: &mut Peer) -> Vec<Value> {
    peer.ask(json!({"action":"dm_list"}))["sessions"]
        .as_array()
        .unwrap()
        .clone()
}

pub fn send(peer: &mut Peer, session: &str, body: &str) {
    ok(
        peer.ask(json!({"action":"dm_send", "session":session, "body":body})),
        "send",
    );
}

/// The channels `peer`'s own node subscribes to. A contact route lives in
/// an anonymous room beside that node and is never joined as a plain room,
/// so none of them is a contact channel, while a chat's channels are listed.
pub fn node_channels(peer: &mut Peer) -> Vec<String> {
    serde_json::from_value(peer.ask(json!({"action":"network"}))["channels"].clone())
        .expect("mesh info lists channels")
}

pub fn on_a_route(channels: &[String]) -> bool {
    channels
        .iter()
        .any(|channel| channel.starts_with("contact-"))
}

/// Polls `observe` until it holds, within the observation budget.
pub fn eventually(what: &str, observe: impl FnMut() -> bool) {
    eventually_within(what, OBSERVATION_BUDGET, observe);
}

/// Polls `observe` until it holds, within `budget`: for a step whose
/// timing is itself the contract under test.
pub fn eventually_within(what: &str, budget: Duration, mut observe: impl FnMut() -> bool) {
    let until = Instant::now() + budget;
    while !observe() {
        assert!(Instant::now() < until, "{what} within {budget:?}");
        // test-policy: wait MOSH-160 -- polls peers in other processes; no event crosses that boundary
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// One chat text: author, body, message id and send time.
pub type Text = (String, String, String, u64);

/// The texts of a chat, without call rows.
pub fn texts(peer: &mut Peer, session: &str) -> Vec<Text> {
    ok(
        peer.ask(json!({"action":"dm_poll", "session":session})),
        "poll",
    )["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["call_event"].is_null())
        .map(|message| {
            (
                message["from_device"].as_str().unwrap().to_string(),
                message["body"].as_str().unwrap().to_string(),
                message["message_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                message["sent_at_ms"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

pub fn has_text(peer: &mut Peer, session: &str, body: &str) -> bool {
    texts(peer, session).iter().any(|text| text.1 == body)
}
