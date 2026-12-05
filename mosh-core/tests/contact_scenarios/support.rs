//! Contact address commands for the scenarios, on API workers whose Tor is
//! the loopback stand-in (`isolated_network_scenario_over_loopback_tor`).
use crate::link_support::Peer;
use serde_json::{json, Value};

/// The owner's name on its link.
pub const OWNER: &str = "Аня";

fn ok(reply: Value, what: &str) -> Value {
    assert!(reply["error"].is_null(), "{what} failed: {reply}");
    reply
}

pub fn address(peer: &mut Peer) -> String {
    let shown = ok(
        peer.ask(json!({"action":"contact_address","name":OWNER})),
        "address",
    );
    shown["link"].as_str().unwrap().to_string()
}

/// Resets the address and returns its new link.
pub fn reset(peer: &mut Peer) -> String {
    let reset = ok(peer.ask(json!({"action":"contact_reset"})), "reset");
    reset["link"].as_str().unwrap().to_string()
}

/// Opens `link` and returns the request id it led to.
pub fn open(peer: &mut Peer, link: &str, name: &str) -> String {
    let opened = ok(
        peer.ask(json!({"action":"contact_open","link":link,"name":name})),
        "open",
    );
    opened["request"]["request_id"]
        .as_str()
        .unwrap()
        .to_string()
}

pub fn write(peer: &mut Peer, request: &str, body: &str) {
    ok(
        peer.ask(json!({"action":"contact_text","request":request,"body":body})),
        "request text",
    );
}

pub fn requests(peer: &mut Peer) -> Vec<Value> {
    let listed = ok(peer.ask(json!({"action":"contact_requests"})), "requests");
    listed.as_array().unwrap().clone()
}

/// Takes `decision` on a request: "contact_accept", "contact_delete" or
/// "contact_block". An opener's delete withdraws its own request.
pub fn decide(peer: &mut Peer, decision: &str, request: &str) {
    ok(
        peer.ask(json!({"action":decision,"request":request})),
        decision,
    );
}

/// The incoming request from `name`, once it holds `texts` texts.
pub fn wait_request(peer: &mut Peer, name: &str, texts: usize) -> Value {
    let listed = peer.wait_reply(
        &format!("{name}'s request with {texts} texts"),
        json!({"action":"contact_requests"}),
        |listed| from(listed, name).is_some_and(|request| messages(request) == texts),
    );
    from(&listed, name).unwrap().clone()
}

fn from<'a>(listed: &'a Value, name: &str) -> Option<&'a Value> {
    listed
        .as_array()?
        .iter()
        .find(|request| request["incoming"] == true && request["name"] == name)
}

fn messages(request: &Value) -> usize {
    request["messages"].as_array().map_or(0, Vec::len)
}

/// The owner's incoming requests by name, sorted.
pub fn incoming_names(peer: &mut Peer) -> Vec<String> {
    let mut names: Vec<String> = requests(peer)
        .iter()
        .filter(|request| request["incoming"] == true)
        .map(|request| request["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

/// The status of the opener's one request.
pub fn status(peer: &mut Peer) -> Value {
    requests(peer)[0]["status"].clone()
}

pub fn wait_delivered(peer: &mut Peer) {
    peer.wait_reply(
        "the request delivered",
        json!({"action":"contact_requests"}),
        |listed| listed[0]["status"] == "delivered",
    );
}

/// Waits until the opener's request names the chat it joined, and returns it.
pub fn joined_chat(opener: &mut Peer) -> String {
    let listed = opener.wait_reply(
        "the request names the chat it became",
        json!({"action":"contact_requests"}),
        |listed| listed[0]["chat_session_id"].is_string(),
    );
    listed[0]["chat_session_id"].as_str().unwrap().to_string()
}

pub fn send(peer: &mut Peer, session: &str, body: &str) {
    peer.ask(json!({"action":"dm_send","argument":session,"body":body}));
}

/// Waits until `peer` holds the chat `session` with every one of `bodies`.
pub fn wait_texts(peer: &mut Peer, session: &str, bodies: &[&str]) {
    peer.wait_reply(
        &format!("{bodies:?} in the chat"),
        json!({"action":"dm_list"}),
        |listed| {
            listed["sessions"]
                .as_array()
                .is_some_and(|sessions| sessions.iter().any(|chat| chat["session_id"] == session))
        },
    );
    peer.wait_reply(
        &format!("{bodies:?} in the chat"),
        json!({"action":"dm_poll","argument":session}),
        |chat| {
            let held = chat["messages"].as_array().cloned().unwrap_or_default();
            bodies
                .iter()
                .all(|body| held.iter().any(|message| message["body"] == *body))
        },
    );
}
