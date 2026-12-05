//! Contact address commands on the public bridge facade (ADR 0056).
use mosh_core::api::contact_address::{self as contact, ContactAddressFailure};
use serde::Serialize;
use serde_json::{json, Value};

pub(super) fn command(action: &str, command: &Value) -> Value {
    let text = |field: &str| command[field].as_str().unwrap_or_default().to_string();
    match action {
        "contact_address" => link(contact::ensure_contact_address(text("name"))),
        "contact_reset" => link(contact::reset_contact_address()),
        "contact_open" => answer(
            contact::open_contact_address(text("link"), text("name"), false).map(|opened| {
                json!({"request": opened.request, "chat_session_id": opened.chat_session_id})
            }),
        ),
        "contact_text" => answer(contact::send_contact_request_text(
            text("request"),
            text("body"),
        )),
        "contact_requests" => answer(contact::list_contact_requests()),
        "contact_accept" => answer(contact::accept_contact_request(text("request"))),
        "contact_delete" => answer(contact::delete_contact_request(text("request"))),
        "contact_block" => answer(contact::block_contact_request(text("request"))),
        "contact_block_chat" => answer(contact::block_contact_chat(text("chat"))),
        "contact_dismiss" => answer(contact::dismiss_joined_contact_request(text("request"))),
        _ => panic!("unknown bridge contact command"),
    }
}

fn link(result: Result<String, ContactAddressFailure>) -> Value {
    result.map_or_else(failure, |link| json!({ "link": link }))
}

fn answer(result: Result<impl Serialize, ContactAddressFailure>) -> Value {
    result.map_or_else(failure, |value| serde_json::to_value(value).unwrap())
}

fn failure(error: ContactAddressFailure) -> Value {
    json!({"error": format!("{:?}", error.kind)})
}
