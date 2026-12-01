use super::*;
use serde_json::{json, Value};

const CONVERSATION: &str = "native-conversation";

/// A pending acceptance of `kind` ("dm" or "group") as the org record stores it.
fn pending_json(kind: &str, conversation: &str) -> Value {
    let offer = if kind == "group" {
        json!({"offer_id": "offer", "from_peer_id": "peer", "from_name": "Bob",
            "group_label": null, "group_invite_uri": "mosh://group"})
    } else {
        json!({"offer_id": "offer", "from_peer_id": "peer", "from_name": "Bob",
            "invite_uri": "mosh://invite"})
    };
    json!({"kind": kind, "conversation_id": conversation, "signer_public": vec![7; 32],
        "offer": offer, "recovery": null})
}

fn record_json(resolved: &[&str], pending: Value) -> Value {
    json!({
        "org_pubkey": "org-key", "org_name": "Work", "mesh_id": "org-mesh",
        "display_name": "Alice", "listen_port": 0, "static_peer": null, "dm_links": [],
        "resolved_offer_ids": resolved, "pending_acceptances": pending,
    })
}

fn record(resolved: &[&str], pending: Value) -> PersistedOrgRecord {
    serde_json::from_value(record_json(resolved, pending)).unwrap()
}

mod merged_org_record {
    use super::*;

    fn merged(candidate: PersistedOrgRecord, stored: Option<PersistedOrgRecord>) -> Value {
        serde_json::to_value(merged_org_record(candidate, stored)).unwrap()
    }

    #[test]
    fn no_stored_record() {
        let a = pending_json("dm", "conversation-a");
        assert_eq!(
            merged(record(&[], json!({"a": a})), None),
            record_json(&[], json!({"a": a}))
        );
    }

    #[test]
    fn a_stored_resolution_of_a_pending_offer() {
        let a = pending_json("dm", "conversation-a");
        let stored = record(&["a"], json!({}));
        assert_eq!(
            merged(record(&[], json!({"a": a})), Some(stored)),
            record_json(&["a"], json!({}))
        );
    }

    #[test]
    fn a_stored_pending_offer_the_candidate_lacks() {
        let a = pending_json("dm", "conversation-a");
        let b = pending_json("group", "conversation-b");
        let stored = record(&[], json!({"b": b}));
        assert_eq!(
            merged(record(&[], json!({"a": a})), Some(stored)),
            record_json(&[], json!({"a": a, "b": b}))
        );
    }

    #[test]
    fn one_offer_pending_in_both() {
        let ours = pending_json("dm", "candidate-conversation");
        let stored = record(&[], json!({"a": pending_json("dm", "stored-conversation")}));
        assert_eq!(
            merged(record(&[], json!({"a": ours})), Some(stored)),
            record_json(&[], json!({"a": ours}))
        );
    }

    #[test]
    fn a_candidate_that_resolves_its_own_pending_offer() {
        let a = pending_json("dm", "conversation-a");
        assert_eq!(
            merged(record(&["a"], json!({"a": a})), None),
            record_json(&["a"], json!({}))
        );
    }
}

mod native_record_completes {
    use super::*;

    fn completes(kind: &str, native: Value) -> Result<bool, PersistenceError> {
        completes_bytes(kind, &serde_json::to_vec(&native).unwrap())
    }

    fn completes_bytes(kind: &str, native: &[u8]) -> Result<bool, PersistenceError> {
        let pending: PendingAcceptance =
            serde_json::from_value(pending_json(kind, CONVERSATION)).unwrap();
        native_record_completes(&pending, native)
    }

    fn dm(session: &str, signer: u8, group: &[u8]) -> Value {
        json!({"session_id": session, "signer_public": vec![signer; 32], "group_id": group})
    }

    fn group(id: &str, signer: u8, mls_group: &[u8], joined: bool) -> Value {
        json!({"group_id": id, "signer_public": vec![signer; 32],
            "mls_group_id": mls_group, "joined": joined})
    }

    #[test]
    fn a_dm_session_with_its_group() {
        assert!(completes("dm", dm(CONVERSATION, 7, &[1])).unwrap());
    }

    #[test]
    fn a_dm_session_of_another_conversation() {
        assert!(!completes("dm", dm("other", 7, &[1])).unwrap());
    }

    #[test]
    fn a_dm_session_of_another_signer() {
        assert!(!completes("dm", dm(CONVERSATION, 8, &[1])).unwrap());
    }

    #[test]
    fn a_dm_session_without_a_group() {
        assert!(!completes("dm", dm(CONVERSATION, 7, &[])).unwrap());
    }

    #[test]
    fn a_joined_group() {
        assert!(completes("group", group(CONVERSATION, 7, &[1], true)).unwrap());
    }

    #[test]
    fn a_group_of_another_conversation() {
        assert!(!completes("group", group("other", 7, &[1], true)).unwrap());
    }

    #[test]
    fn a_group_of_another_signer() {
        assert!(!completes("group", group(CONVERSATION, 8, &[1], true)).unwrap());
    }

    #[test]
    fn a_group_not_yet_joined() {
        assert!(!completes("group", group(CONVERSATION, 7, &[1], false)).unwrap());
    }

    #[test]
    fn a_group_without_its_mls_group() {
        assert!(!completes("group", group(CONVERSATION, 7, &[], true)).unwrap());
    }

    #[test]
    fn a_dm_record_read_as_a_group() {
        assert_eq!(
            completes_bytes(
                "group",
                br#"{"session_id":"native-conversation","group_id":[1]}"#
            )
            .unwrap_err()
            .to_string(),
            "persistence json error: invalid type: sequence, expected a string at line 1 column 47"
        );
    }
}
