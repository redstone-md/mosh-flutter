//! Worker processes of the contact address scenarios: an installation that
//! answers contact and DM commands, and the scenario's anonymous room core.
use super::worker_process::{result, serve, start, store, Started};
use crate::link_support::stdio;

use mosh_core::moss_ffi::{
    dual_protocol_port, node_config_json, MossFfiRuntime, MossNode, MossNodeConfig,
};
use mosh_core::private_dm_runtime::PrivateDmRuntime;
use serde_json::{json, Value};
use std::sync::Arc;

/// An installation that answers contact and DM commands.
pub fn installation() {
    let Started { node, dm, .. } = start();
    serve(|action, request| command(&mut dm.lock().unwrap(), &node, action, request));
}

pub(super) fn command(
    dm: &mut PrivateDmRuntime,
    node: &MossNode,
    action: &str,
    request: &Value,
) -> Value {
    let text = |field: &str| request[field].as_str().unwrap_or_default().to_string();
    match action {
        "snapshot" | "dm_list" => result(dm.list_sessions()),
        "network" => serde_json::from_str(&node.mesh_info_json().unwrap()).unwrap(),
        "dm_poll" => result(dm.poll_session(&text("session"))),
        "dm_send" => result(dm.send_message(&text("session"), text("body"))),
        "address" => result(dm.ensure_contact_address(&text("name"))),
        "open" => result(dm.open_contact_address(&text("link"), &text("name"), false)),
        "text" => result(dm.send_contact_request_text(&text("request"), text("body"))),
        "requests" => result(dm.list_contact_requests()),
        "accept" => result(dm.accept_contact_request(&text("request"))),
        "delete" => result(dm.delete_contact_request(&text("request"))),
        "block" => result(dm.block_contact_request(&text("request"))),
        "dismiss" => result(dm.dismiss_joined_contact_request(&text("request"))),
        "block_chat" => result(dm.block_contact_chat(&text("session"))),
        "reset" => result(dm.reset_contact_address()),
        _ => panic!("unknown contact command {action}"),
    }
}

/// The scenario's anonymous room core: a relaying Moss node on loopback that
/// stores host records as a public core would.
pub fn core() {
    stdio::isolate_from_moss();
    let _store = store();
    let port = dual_protocol_port();
    let mut config: Value = serde_json::from_str(&node_config_json(&MossNodeConfig {
        listen_port: port,
        static_peer: None,
        bind_interface: None,
    }))
    .unwrap();
    config["nat"]["assume_public_reachable"] = json!(true);
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    let node = moss.init_node("contact-core", &config.to_string()).unwrap();
    node.start().unwrap();
    serve(|action, _| match action {
        "snapshot" => json!({}),
        "network" => json!({"listen_port": port}),
        _ => panic!("unknown core command {action}"),
    });
    drop(node);
}
