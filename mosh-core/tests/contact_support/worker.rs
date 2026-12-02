//! Worker processes of the contact address scenarios: an installation that
//! answers contact and DM commands, and the scenario's anonymous room core.
use crate::link_support::stdio;

use mosh_core::attachment_store::AttachmentStore;
use mosh_core::moss_ffi::{
    dual_protocol_port, node_config_json, set_moss_keystore, MossFfiRuntime, MossNode,
    MossNodeConfig,
};
use mosh_core::persistence::Persistence;
use mosh_core::private_dm_runtime::PrivateDmRuntime;
use mosh_core::shared_node::SharedMossNode;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(super) fn store() -> Arc<Persistence> {
    let dir = PathBuf::from(std::env::var("MOSH_LINK_TEST_DIR").unwrap());
    mosh_core::api::private_dm::set_app_data_dir(dir.to_string_lossy().into_owned()).unwrap();
    let key = std::fs::read(dir.join("storage-key.bin"))
        .unwrap()
        .try_into()
        .unwrap();
    let store = Arc::new(Persistence::open_with_dek(&dir.join("history.redb"), key).unwrap());
    set_moss_keystore(store.clone());
    store
}

pub(super) fn serve(mut answer: impl FnMut(&str, &Value) -> Value) {
    for line in std::io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let action = request["action"].as_str().unwrap();
        if action == "shutdown" {
            break;
        }
        println!("MOSH_TEST_JSON {}", answer(action, &request));
        std::io::stdout().flush().unwrap();
    }
}

/// One installation's node and DM runtime, the runtime serviced on its own
/// thread as the bridge does.
pub(super) struct Started {
    pub store: Arc<Persistence>,
    pub shared: Arc<SharedMossNode>,
    pub node: Arc<MossNode>,
    pub dm: Arc<Mutex<PrivateDmRuntime>>,
}

pub(super) fn start() -> Started {
    stdio::isolate_from_moss();
    let store = store();
    let dir = PathBuf::from(std::env::var("MOSH_LINK_TEST_DIR").unwrap());
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    moss.install_keystore().unwrap();
    let shared = SharedMossNode::new(moss);
    let node = shared.acquire(0, None).unwrap();
    let attachments = Arc::new(AttachmentStore::new(dir).unwrap());
    let mut runtime =
        PrivateDmRuntime::from_shared_node(shared.clone(), attachments, Some(store.clone()));
    runtime.rehydrate();
    let dm = Arc::new(Mutex::new(runtime));
    let service = dm.clone();
    std::thread::spawn(move || loop {
        service.lock().unwrap().service();
        // test-policy: wait MOSH-160 -- the worker services its runtime on a cadence, as the bridge thread does
        std::thread::sleep(Duration::from_millis(100));
    });
    Started {
        store,
        shared,
        node,
        dm,
    }
}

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
        "open" => result(dm.open_contact_address(&text("link"), &text("name"))),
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

fn result<T: Serialize, E: std::fmt::Display>(result: Result<T, E>) -> Value {
    match result {
        Ok(value) => serde_json::to_value(value).unwrap(),
        Err(error) => json!({"error":error.to_string()}),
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
