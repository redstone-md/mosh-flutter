//! One contact address across an account's linked devices, between
//! independent installations on the public bridge facade (ADR 0056).
//!
//! A request reaches the owner only through the address's .onion (ADR 0058),
//! and these workers keep Tor down (`MOSH_TEST_TOR=off`), so requests and
//! decisions are tested on the memory net's contact suite and a route over
//! the live network in `tor_dm`. What crosses between the processes here is
//! the address itself, which the account's devices share over their own
//! direct path.
#[allow(
    dead_code,
    reason = "Contact scenarios use the linking subset of the shared process harness"
)]
mod link_support;

use link_support::{isolated_network_scenario, peer_process, Peer};
use serde_json::{json, Value};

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

fn address(peer: &mut Peer) -> Value {
    peer.ask(json!({"action":"contact_address","name":"Аня"}))
}

/// Waits until `peer` shows `link`. A linked device answers `Syncing`
/// while it still fetches the address from its sibling.
fn shows(peer: &mut Peer, link: &Value) {
    peer.wait_reply(
        "the account's link",
        json!({"action":"contact_address","name":"Аня"}),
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
    let link = address(&mut first)["link"].clone();
    assert!(link.is_string(), "{link}");
    shows(&mut second, &link);

    second.restart();
    assert_eq!(address(&mut second)["link"], link, "kept through a restart");

    let reset = second.ask(json!({"action":"contact_reset"}))["link"].clone();
    assert!(reset.is_string() && reset != link, "{reset}");
    shows(&mut first, &reset);
    first.restart();
    assert_eq!(address(&mut first)["link"], reset, "the reset holds");
}
