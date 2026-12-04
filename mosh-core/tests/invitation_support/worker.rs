//! Reuse process/stdout and encrypted MLS probes; only invitation commands differ.
use super::worker_process::{result, serve, start, Started};
use crate::link_support::crypto;

use mosh_core::diagnostics_log;
use mosh_core::moss_ffi::MossNode;
use mosh_core::persistence::Persistence;
use mosh_core::private_dm_runtime::{AcceptInviteRequest, PrivateDmRuntime, StartSessionRequest};
use serde_json::{json, Value};

pub fn run() {
    let Started {
        store, node, dm, ..
    } = start();
    serve(|action, request| command(&mut dm.lock().unwrap(), &node, &store, action, request));
}

fn command(
    dm: &mut PrivateDmRuntime,
    node: &MossNode,
    store: &Persistence,
    action: &str,
    request: &Value,
) -> Value {
    let id = request["argument"].as_str().unwrap_or_default();
    match action {
        "snapshot" | "dm_list" => result(dm.list_sessions()),
        "network" => serde_json::from_str(&node.mesh_info_json().unwrap()).unwrap(),
        "create" => result(dm.create_pending_invite(StartSessionRequest {
            display_name: "Creator".into(),
            listen_port: 0,
            static_peer: None,
        })),
        "pending" => result(dm.list_pending_invites()),
        "replace" => result(dm.replace_invite(id)),
        "open" => result(dm.open_session(id)),
        "dm_poll" => result(dm.poll_session(id)),
        "dm_accept" => result(dm.accept_invite(AcceptInviteRequest {
            invite_uri: id.into(),
            display_name: request["name"].as_str().unwrap().into(),
            listen_port: 0,
            static_peer: None,
            in_person: false,
        })),
        "dm_send" => result(dm.send_message(id, request["body"].as_str().unwrap().into())),
        "evidence" => {
            dm.service();
            let mut status = crypto::command(store, "crypto_status", id, request);
            let reason = request["reason"].as_str().unwrap();
            status["rejections"] = json!(rejections(id, reason));
            status
        }
        _ => panic!("unknown invitation command"),
    }
}

// Read existing rejection evidence without returning tokens or log text.
fn rejections(id: &str, reason: &str) -> usize {
    let Some(path) = diagnostics_log::current_log_path() else {
        return 0;
    };
    let log = std::fs::read_to_string(path).unwrap();
    let marker = format!(" frame {id} dropping inbound frame: invalid invite: {reason}");
    log.lines().filter(|line| line.contains(&marker)).count()
}
