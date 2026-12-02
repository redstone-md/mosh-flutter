//! An installation that can link to the account's other devices: the
//! contact installation plus its device-link runtime, serviced on its own
//! thread as the bridge does.
use super::worker::{command, serve, start, Started};
use mosh_core::device_link::DeviceLinkRuntime;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn installation() {
    let Started {
        store,
        shared,
        node,
        dm,
    } = start();
    let link = Arc::new(Mutex::new(DeviceLinkRuntime::open(shared, store).unwrap()));
    let service = link.clone();
    std::thread::spawn(move || loop {
        let _ = service.lock().unwrap().service();
        // test-policy: wait MOSH-165 -- the worker services its runtime on a cadence, as the bridge thread does
        std::thread::sleep(Duration::from_millis(100));
    });
    serve(|action, request| {
        let argument = request["argument"].as_str().unwrap_or_default().to_string();
        let mut link = link.lock().unwrap();
        let linked = match action {
            "snapshot" => link.snapshot(),
            "qr" => link.begin_link(),
            "import" => link.join_link(argument, "Linked desktop".into()),
            "approve" => link.approve(argument),
            "connect" => {
                return json!({"connected": node.connect(&argument).is_ok(), "retryable": true})
            }
            _ => {
                drop(link);
                return command(&mut dm.lock().unwrap(), &node, action, request);
            }
        };
        linked.map_or_else(
            |error| json!({"error": format!("{:?}", error.kind)}),
            |snapshot| serde_json::to_value(snapshot).unwrap(),
        )
    });
}

/// Links `linked` to `original`'s account through the QR exchange.
pub fn pair(original: &mut crate::link_support::Peer, linked: &mut crate::link_support::Peer) {
    original.connect(linked);
    let qr = original.ask(json!({"action":"qr"}));
    linked.ask(json!({"action":"import","argument":qr["qr_uri"]}));
    original.wait_phase("AwaitingApproval");
    let code: Value = linked.wait_phase("AwaitingConfirmation")["confirmation_code"].clone();
    original.ask(json!({"action":"approve","argument":code}));
    original.wait_phase("Linked");
    linked.wait_phase("Linked");
}
