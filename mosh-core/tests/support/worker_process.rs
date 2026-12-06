//! The body every installation worker process shares: its store, its Moss
//! node and DM runtime serviced as the bridge does, and the loop that
//! answers JSON commands on stdin.
use crate::link_support::stdio;

use mosh_core::account_key::set_account_keystore;
use mosh_core::attachment_store::AttachmentStore;
use mosh_core::moss_ffi::{MossFfiRuntime, MossNode};
use mosh_core::persistence::Persistence;
use mosh_core::private_dm_runtime::{MossDmTransport, PrivateDmRuntime};
use mosh_core::shared_node::SharedMossNode;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn test_dir() -> PathBuf {
    PathBuf::from(std::env::var("MOSH_LINK_TEST_DIR").unwrap())
}

/// The worker's encrypted store, which also keeps its Moss identity.
pub fn store() -> Arc<Persistence> {
    let dir = test_dir();
    mosh_core::api::private_dm::set_app_data_dir(dir.to_string_lossy().into_owned()).unwrap();
    let key = std::fs::read(dir.join("storage-key.bin"))
        .unwrap()
        .try_into()
        .unwrap();
    let store = Arc::new(Persistence::open_with_dek(&dir.join("history.redb"), key).unwrap());
    set_account_keystore(store.clone());
    store
}

/// One installation's node and DM runtime.
pub struct Started {
    pub store: Arc<Persistence>,
    #[allow(
        dead_code,
        reason = "Only workers that add a device-link runtime share the node."
    )]
    pub shared: Arc<SharedMossNode>,
    pub node: Arc<MossNode>,
    pub dm: Arc<Mutex<PrivateDmRuntime>>,
}

/// Starts the installation, its DM runtime serviced on its own thread.
pub fn start() -> Started {
    stdio::isolate_from_moss();
    let store = store();
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    let shared = SharedMossNode::new(moss);
    let node = shared.acquire(0, None).unwrap();
    let attachments = Arc::new(AttachmentStore::new(test_dir()).unwrap());
    let mut runtime = PrivateDmRuntime::from_shared_node(
        shared.clone(),
        MossDmTransport::new(shared.clone()),
        attachments,
        Some(store.clone()),
    );
    runtime.rehydrate();
    let dm = Arc::new(Mutex::new(runtime));
    let service = dm.clone();
    keep_servicing(move || service.lock().unwrap().service());
    Started {
        store,
        shared,
        node,
        dm,
    }
}

/// Runs `service` on its own thread on the bridge's cadence.
pub fn keep_servicing(mut service: impl FnMut() + Send + 'static) {
    std::thread::spawn(move || loop {
        service();
        // test-policy: wait MOSH-160 -- the worker services its runtime on a cadence, as the bridge thread does
        std::thread::sleep(Duration::from_millis(100));
    });
}

/// Answers each command on stdin with `answer` until `shutdown`.
pub fn serve(mut answer: impl FnMut(&str, &Value) -> Value) {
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

/// A command's reply: the value, or its error as text.
pub fn result<T: Serialize, E: std::fmt::Display>(result: Result<T, E>) -> Value {
    match result {
        Ok(value) => serde_json::to_value(value).unwrap(),
        Err(error) => json!({"error":error.to_string()}),
    }
}
