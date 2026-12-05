//! Resetting a contact address between processes, over the loopback
//! stand-in for Tor (ADR 0056, "Reset"). One scenario covers the request
//! still undecided at the reset, a blocked opener asking again, an opener
//! of the old link and one of the new, so setup, attack and control stay
//! together as ADR 0056 allows.
use super::support::*;
use crate::link_support::{isolated_network_scenario_over_loopback_tor, Peer};

/// An opener whose request reached the owner with one text, and its id.
fn requested(owner: &mut Peer, link: &str, name: &str) -> (Peer, String) {
    let mut opener = Peer::new_api();
    let request = open(&mut opener, link, name);
    write(&mut opener, &request, &format!("Привет от {name}"));
    wait_request(owner, name, 1);
    (opener, request)
}

#[test]
fn a_reset_address_admits_no_one_new_while_a_waiting_request_goes_on() {
    let _network = isolated_network_scenario_over_loopback_tor();
    let mut owner = Peer::new_api();
    let old = address(&mut owner);
    let (mut waiting, waiting_request) = requested(&mut owner, &old, "Вера");
    let (mut blocked, spam) = requested(&mut owner, &old, "Гена");
    let blocked_id = wait_request(&mut owner, "Гена", 1)["request_id"].clone();
    decide(&mut owner, "contact_block", blocked_id.as_str().unwrap());

    let new = reset(&mut owner);
    assert_ne!(new, old);
    assert_eq!(address(&mut owner), new);
    write(&mut waiting, &waiting_request, "Вера после сброса");
    wait_request(&mut owner, "Вера", 2);

    // The blocked opener withdraws and asks again through the new link, and
    // a stranger opens the old one; both start before the control opener
    // of the new link, so they had the same chance to be stored.
    decide(&mut blocked, "contact_delete", &spam);
    open(&mut blocked, &new, "Гена");
    let mut late = Peer::new_api();
    open(&mut late, &old, "Гоша");
    let _fresh = requested(&mut owner, &new, "Даша");
    assert_eq!(incoming_names(&mut owner), ["Вера", "Даша"]);
    assert_eq!(status(&mut blocked), "sending", "the block holds");
    assert_eq!(status(&mut late), "sending", "the old link admits no one");
}
