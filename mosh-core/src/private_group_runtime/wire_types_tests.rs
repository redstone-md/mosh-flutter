use super::PersistedGroupSession;
use serde_json::{json, Value};

/// A group record as saved before the fork flag existed.
fn record_without_the_flag() -> Value {
    json!({
        "group_id": "group-1",
        "mesh_id": "mesh-1",
        "label": null,
        "names": {
            "current": null,
            "previous": null,
            "previous_label": null,
            "pending": false,
            "error": null
        },
        "display_name": "Alice",
        "participant_id": "participant-1",
        "device_fingerprint": "device-1",
        "creator_fingerprint": "creator-1",
        "current_admin_fingerprint": "creator-1",
        "is_admin": true,
        "invite_uri": null,
        "joined": true,
        "signer_public": [1, 2],
        "mls_group_id": [3, 4],
        "listen_port": 0,
        "static_peer": null,
        "org_pubkey": "org-1"
    })
}

fn read(record: Value) -> PersistedGroupSession {
    serde_json::from_value(record).unwrap()
}

mod persisted_group_session {
    use super::*;

    #[test]
    fn a_record_without_the_fork_flag() {
        assert!(!read(record_without_the_flag()).forked_off);
    }

    #[test]
    fn a_group_that_did_not_fork() {
        let record = read(record_without_the_flag());
        assert_eq!(
            serde_json::to_value(record).unwrap(),
            record_without_the_flag()
        );
    }

    #[test]
    fn a_group_that_lost_a_fork() {
        let mut record = read(record_without_the_flag());
        record.forked_off = true;
        let mut expected = record_without_the_flag();
        expected["forked_off"] = json!(true);
        assert_eq!(serde_json::to_value(record).unwrap(), expected);
    }
}
