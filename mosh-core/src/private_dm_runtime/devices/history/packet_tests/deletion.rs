use super::*;

#[test]
fn authenticated_legacy_history_can_be_erased_across_own_devices() {
    let f = &mut Fixture::new();
    let packet = f.packet(
        &f.source,
        DeviceMessage::HistoryBatch(
            f.batch(0, vec![record("old-1", "first"), record("old-2", "second")]),
        ),
    );
    f.receive(&packet).unwrap();
    let snapshot = f.snapshot();
    assert!(snapshot
        .messages
        .iter()
        .all(|m| m
            .metadata
            .as_ref()
            .is_some_and(|metadata| !metadata.local_only
                && metadata.origin.is_none()
                && metadata.deletion_key.is_some())));
    let deleted = f
        .runtime
        .delete_messages(
            &f.session,
            &["old-1".into()],
            crate::message_deletion::DeleteScope::ForMe,
        )
        .unwrap();
    assert_eq!(deleted.local_only_count, 0);
    let store = f.runtime.sessions.persistence().unwrap();
    assert_eq!(
        store
            .account_deletions(&f.receiver.roster().user_id())
            .unwrap()
            .len(),
        1
    );
    f.runtime.rehydrate();
    let snapshot = f.snapshot();
    assert_eq!(snapshot.messages.len(), 1);
    assert_eq!(snapshot.messages[0].body, "second");
}

#[test]
fn legacy_source_preserves_verified_live_origins() {
    let f = &mut Fixture::new();
    let crypto = &f.peers[&f.contact.device().device_id];
    let origin = crate::message_deletion::MessageOrigin::sign_mls(
        &format!("dm:{}", f.session),
        "overlap",
        b"live",
        crypto,
        None,
        None,
    )
    .unwrap();
    let mut live = record("overlap", "live");
    live.metadata = Some(crate::message_deletion::MessageMetadata {
        origin: Some(origin.clone()),
        ..Default::default()
    });
    f.runtime
        .session_mut(&f.session)
        .unwrap()
        .messages
        .push(live.clone().into_message());
    live.metadata = None;
    let packet = f.packet(
        &f.source,
        DeviceMessage::HistoryBatch(f.batch(0, vec![live, record("other", "second")])),
    );
    f.receive(&packet).unwrap();
    assert_eq!(f.history_sync(), Some(DmHistorySyncState::Complete));
    let snapshot = f.snapshot();
    assert_eq!(snapshot.messages.len(), 2);
    let overlap = snapshot
        .messages
        .iter()
        .find(|m| m.message_id.as_deref() == Some("overlap"))
        .unwrap();
    assert_eq!(overlap.metadata.as_ref().unwrap().origin, Some(origin));
}

// The source exports a message it deleted as a tombstone. When this device
// still shows the message, the tombstone must not stall the import: the
// deletion reaches this device through the deletion protocol, which carries
// the authority a bare marker does not, so the live copy stays until then.
#[test]
fn a_tombstone_for_a_live_local_message_does_not_stall_the_import() {
    let f = &mut Fixture::new();
    let crypto = &f.peers[&f.contact.device().device_id];
    let origin = crate::message_deletion::MessageOrigin::sign_mls(
        &format!("dm:{}", f.session),
        "overlap",
        b"live",
        crypto,
        None,
        None,
    )
    .unwrap();
    let mut live = record("overlap", "live");
    live.metadata = Some(crate::message_deletion::MessageMetadata {
        origin: Some(origin),
        ..Default::default()
    });
    // A call row exports as text once its tombstone has erased the event.
    let mut call = record("call-row", "").into_message();
    call.call_event = Some(crate::private_dm_runtime::CallEvent {
        kind: "missed".into(),
        duration_ms: 0,
        call_id: "call-row".into(),
    });
    let messages = &mut f.runtime.session_mut(&f.session).unwrap().messages;
    messages.push(live.clone().into_message());
    messages.push(call);
    let packet = f.packet(
        &f.source,
        DeviceMessage::HistoryBatch(
            f.batch(0, vec![tombstone(live), tombstone(record("call-row", ""))]),
        ),
    );
    f.receive(&packet).unwrap();
    assert_eq!(f.history_sync(), Some(DmHistorySyncState::Complete));
    let snapshot = f.snapshot();
    let row = |id: &str| {
        snapshot
            .messages
            .iter()
            .find(|m| m.message_id.as_deref() == Some(id))
            .unwrap()
    };
    assert_eq!(row("overlap").body, "live");
    assert!(row("call-row").call_event.is_some());
}

// A tombstone carries no text, with or without an origin: a batch that
// marks a row deleted yet keeps its body must not restore that text.
#[test]
fn a_tombstone_with_text_is_refused() {
    let f = &mut Fixture::new();
    let mut marked = tombstone(record("gone", ""));
    marked.body = "secret".into();
    let packet = f.packet(
        &f.source,
        DeviceMessage::HistoryBatch(f.batch(0, vec![marked])),
    );
    assert!(f.receive(&packet).is_err());
    assert!(f.snapshot().messages.iter().all(|m| m.body != "secret"));
}

fn tombstone(mut record: TextRecord) -> TextRecord {
    record.body.clear();
    record
        .metadata
        .get_or_insert_with(Default::default)
        .deletion = Some(crate::message_deletion::DeletionMarker {
        scope: crate::message_deletion::DeleteScope::ForEveryone,
        status: crate::message_deletion::DeletionStatus::Confirmed,
        administrator: None,
    });
    record
}
