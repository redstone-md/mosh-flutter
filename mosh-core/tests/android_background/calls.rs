//! Calls a stopped or waiting installation still owes: an admitted call
//! holds the transport, and the background call buttons act only on the
//! current authenticated call.
use super::*;

#[test]
fn stop_waits_for_admitted_call_then_releases_the_transport() {
    let _network = isolated_network_scenario();
    let mut caller = Peer::new_api();
    let mut callee = Peer::new_api();
    let invite = caller.ask(json!({"action":"dm_invite"}));
    let id = invite["session_id"].as_str().unwrap();
    callee.ask(json!({"action":"dm_accept","argument":invite["invite_uri"]}));
    for peer in [&mut caller, &mut callee] {
        wait(peer, json!({"action":"dm_poll","argument":id}), |s| {
            s["state"] == "connected"
        });
        peer.ask(json!({"action":"background_set","interactive":true,"waiting":true}));
    }
    let started = caller.ask(json!({"action":"call_start","argument":id}));
    assert!(started.get("error").is_none(), "{started}");
    let call = started["call_id"].as_str().unwrap();
    let stopped =
        caller.ask(json!({"action":"background_set","interactive":false,"waiting":false}));
    assert_eq!(stopped["waiting_enabled"], false);
    assert_eq!(stopped["current_calls"], 1);
    assert_eq!(stopped["actual_mode"], "active");
    caller.ask(json!({"action":"call_end","argument":id,"call_id":call}));
    let off = wait(&mut caller, json!({"action":"background_status"}), |s| {
        s["actual_mode"] == "offline"
    });
    assert_eq!(off["current_calls"], 0);
    assert_eq!(off["waiting_enabled"], false);
}

#[test]
fn authenticated_background_call_buttons_expire_and_do_not_accept_media() {
    let _network = isolated_network_scenario();
    let mut caller = Peer::new_api();
    let mut callee = Peer::new_api();
    let invite = caller.ask(json!({"action":"dm_invite"}));
    let id = invite["session_id"].as_str().unwrap();
    callee.ask(json!({"action":"dm_accept","argument":invite["invite_uri"]}));
    for peer in [&mut caller, &mut callee] {
        wait(peer, json!({"action":"dm_poll","argument":id}), |s| {
            s["state"] == "connected"
        });
        peer.ask(json!({"action":"background_set","interactive":true,"waiting":true}));
    }
    let stale = callee.ask(json!({"action":"background_call_action", "capability":"0".repeat(64)}));
    assert_eq!(stale["outcome"], "stale");
    let started = caller.ask(json!({"action":"call_start","argument":id}));
    let call = started["call_id"].as_str().unwrap();
    let entry = call_entry(&mut callee, call, "incoming");
    let answer = entry["call"]["answer_capability"].as_str().unwrap();
    assert_eq!(answer.len(), 64);
    let applied = callee.ask(json!({"action":"background_call_action", "capability":answer}));
    assert_eq!(applied["outcome"], "applied");
    assert_eq!(applied["action"], "answer");
    assert_eq!(applied["target"]["id"], id);
    let current = callee.ask(json!({"action":"dm_poll", "argument":id}));
    assert_eq!(
        current["pending_call"]["answer_pending"], false,
        "answer intent alone must not accept or capture"
    );
    let replay = callee.ask(json!({"action":"background_call_action", "capability":answer}));
    assert_eq!(replay["outcome"], "stale");
    let renewed = call_entry(&mut callee, call, "incoming");
    assert_eq!(renewed["id"], entry["id"]);
    assert_ne!(renewed["call"]["answer_capability"], answer);
    assert!(renewed["revision"].as_u64() > entry["revision"].as_u64());
    caller.ask(json!({"action":"call_end","argument":id,"call_id":call}));
    let ended = wait(&mut callee, json!({"action":"background_pending"}), |s| {
        s.as_array()
            .is_some_and(|items| items.iter().any(|item| item["call"]["phase"] == "ended"))
    });
    let ended = ended
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["call"]["phase"] == "ended")
        .unwrap();
    assert_eq!(entry["id"], ended["id"]);
    assert!(ended["revision"].as_u64() > entry["revision"].as_u64());
    let decline = entry["call"]["decline_capability"].as_str().unwrap();
    let stale = callee.ask(json!({"action":"background_call_action", "capability":decline}));
    assert_eq!(stale["outcome"], "stale");
}

#[test]
fn background_decline_and_active_hangup_use_the_current_authenticated_call() {
    let _network = isolated_network_scenario();
    let mut caller = Peer::new_api();
    let mut callee = Peer::new_api();
    let invite = caller.ask(json!({"action":"dm_invite"}));
    let id = invite["session_id"].as_str().unwrap();
    callee.ask(json!({"action":"dm_accept","argument":invite["invite_uri"]}));
    for peer in [&mut caller, &mut callee] {
        wait(peer, json!({"action":"dm_poll","argument":id}), |s| {
            s["state"] == "connected"
        });
        peer.ask(json!({"action":"background_set","interactive":true,"waiting":true}));
    }
    let started = caller.ask(json!({"action":"call_start","argument":id}));
    let call = started["call_id"].as_str().unwrap();
    let incoming = call_entry(&mut callee, call, "incoming");
    let decline = &incoming["call"]["decline_capability"];
    let applied = callee.ask(json!({"action":"background_call_action", "capability":decline}));
    assert_eq!(applied["action"], "decline");
    call_entry(&mut caller, call, "ended");
    let started = caller.ask(json!({"action":"call_start","argument":id}));
    let call = started["call_id"].as_str().unwrap();
    call_entry(&mut callee, call, "incoming");
    callee.ask(json!({"action":"call_accept", "argument":id, "call_id":call}));
    let active = call_entry(&mut callee, call, "active");
    let hangup = &active["call"]["hangup_capability"];
    let applied = callee.ask(json!({"action":"background_call_action", "capability":hangup}));
    assert_eq!(applied["outcome"], "applied");
    assert_eq!(applied["action"], "hangup");
    let replay = callee.ask(json!({"action":"background_call_action", "capability":hangup}));
    assert_eq!(replay["outcome"], "stale");
    call_entry(&mut caller, call, "ended");
}
