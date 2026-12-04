//! Contact address commands on the public bridge facade (ADR 0056).
use mosh_core::api::contact_address::{self, ContactAddressFailure};
use serde_json::{json, Value};

pub(super) fn command(action: &str, command: &Value) -> Value {
    let link = match action {
        "contact_address" => {
            contact_address::ensure_contact_address(command["name"].as_str().unwrap().into())
        }
        "contact_reset" => contact_address::reset_contact_address(),
        _ => panic!("unknown bridge contact command"),
    };
    link.map_or_else(failure, |link| json!({ "link": link }))
}

fn failure(error: ContactAddressFailure) -> Value {
    json!({"error": format!("{:?}", error.kind)})
}
