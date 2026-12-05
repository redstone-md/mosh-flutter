use std::path::PathBuf;

use mosh_core::api::{anonymity, conversation, device_link, private_dm};
use mosh_core::private_dm_runtime::{AcceptInviteRequest, StartSessionRequest};
use serde_json::{json, Value};

#[path = "attachments.rs"]
mod attachments;
#[path = "background.rs"]
mod background;
#[path = "calls.rs"]
mod calls;
#[path = "contact.rs"]
mod contact;
#[path = "plus.rs"]
mod plus;

/// Exercise the public bridge facade with real shared resources and discovery.
pub(super) fn run(dir: PathBuf) {
    private_dm::set_app_data_dir(dir.to_string_lossy().into_owned()).unwrap();
    private_dm::set_history_dek(std::fs::read(dir.join("storage-key.bin")).unwrap()).unwrap();
    super::serve(answer);
}

fn answer(action: &str, command: &Value) -> Value {
    let argument = command["argument"].as_str().unwrap_or_default().to_owned();
    if action.starts_with("background_") {
        return background::command(action, command);
    }
    if action.starts_with("plus_") {
        return plus::command(action, &argument, command);
    }
    if action.starts_with("call_") {
        return calls::command(action, &argument, command);
    }
    if action.starts_with("attachment_") || action.starts_with("chat_") {
        return attachments::command(action, &argument, command);
    }
    if action.starts_with("dm_") {
        return dm_command(action, argument, command);
    }
    if action.starts_with("contact_") {
        return contact::command(action, command);
    }
    if matches!(action, "names" | "name_set" | "name_reset") {
        return names_command(action, &argument, command);
    }
    let result = match action {
        "snapshot" => device_link::snapshot(),
        "qr" => device_link::begin_link(),
        "import" => device_link::join_link(
            argument,
            command["name"].as_str().unwrap_or_default().into(),
        ),
        "approve" => device_link::approve(argument),
        "cancel" => device_link::cancel(),
        "revoke" => device_link::revoke(argument),
        _ => panic!("unknown bridge command"),
    };
    match result {
        Ok(snapshot) => serde_json::to_value(snapshot).unwrap(),
        Err(error) => json!({"error":error.kind}),
    }
}

fn dm_command(action: &str, argument: String, command: &Value) -> Value {
    match action {
        "dm_invite" => {
            let invite = private_dm::create_invite(StartSessionRequest {
                display_name: "Original desktop".into(),
                listen_port: 0,
                static_peer: None,
            })
            .unwrap();
            // These scenarios test the Moss path: both sides trust each
            // other, the way contacts met in person do (MOSH-175).
            anonymity::set_contact_trusted(invite.session_id.clone(), true).unwrap();
            serde_json::to_value(invite).unwrap()
        }
        "dm_accept" => serde_json::to_value(
            private_dm::accept_invite(AcceptInviteRequest {
                display_name: "Counterpart".into(),
                invite_uri: argument,
                listen_port: 0,
                static_peer: None,
                in_person: true,
            })
            .unwrap(),
        )
        .unwrap(),
        "dm_list" => serde_json::to_value(private_dm::list_sessions().unwrap()).unwrap(),
        "dm_poll" => serde_json::to_value(private_dm::poll_session(argument).unwrap()).unwrap(),
        "dm_send" => {
            conversation::send(
                conversation::BridgeConversationRef {
                    kind: conversation::BridgeConversationKind::Dm,
                    id: argument,
                },
                command["body"].as_str().unwrap().into(),
            )
            .unwrap();
            json!({})
        }
        "dm_receipts" | "dm_viewed" => receipt_command(action, argument, command),
        "dm_trust" => serde_json::to_value(
            anonymity::set_contact_trusted(argument, command["trusted"].as_bool().unwrap())
                .unwrap(),
        )
        .unwrap(),
        // Sets the switch when the command names `enabled`; answers it.
        "dm_always_anonymous" => {
            if let Some(enabled) = command["enabled"].as_bool() {
                anonymity::set_always_anonymous(enabled).unwrap();
            }
            json!({"enabled": anonymity::always_anonymous()})
        }
        _ => panic!("unknown bridge DM command"),
    }
}

fn receipt_command(action: &str, argument: String, command: &Value) -> Value {
    match action {
        "dm_receipts" => {
            private_dm::set_read_receipts_enabled(command["enabled"].as_bool().unwrap()).unwrap();
        }
        "dm_viewed" => {
            conversation::mark_viewed(conversation::BridgeConversationRef {
                kind: conversation::BridgeConversationKind::Dm,
                id: argument,
            })
            .unwrap();
        }
        _ => unreachable!(),
    }
    json!({})
}

fn names_command(action: &str, argument: &str, command: &Value) -> Value {
    use conversation::{BridgeConversationKind as Kind, BridgeConversationRef as Ref};
    let result = if action == "names" {
        conversation::names::personal_names()
    } else {
        let (kind, id) = argument.split_once(':').unwrap();
        let reference = Ref {
            kind: match kind {
                "dm" => Kind::Dm,
                "channel" => Kind::Channel,
                "group" => Kind::Group,
                _ => panic!("invalid conversation kind"),
            },
            id: id.into(),
        };
        let accepted = if action == "name_set" {
            conversation::names::rename(reference, command["name"].as_str().unwrap().into())
        } else {
            conversation::names::reset_name(reference)
        };
        accepted.and_then(|_| conversation::names::personal_names())
    };
    match result {
        Ok(snapshot) => serde_json::to_value(snapshot).unwrap(),
        Err(error) => json!({"error":format!("{:?}", error.kind)}),
    }
}
