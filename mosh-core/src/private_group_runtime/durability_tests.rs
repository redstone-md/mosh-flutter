use super::*;
use crate::moss_ffi::{
    drain_received_messages, fail_next_test_publish, fail_next_test_publish_on,
    TestPublishFailureGuard, MOSS_TEST_LOCK,
};
use crate::private_group_runtime::test_store::open_test_store;

use crate::test_temp_directory::TempDirectory;

#[path = "retry_authentication_tests.rs"]
mod retry_authentication;

#[path = "durability_tests/welcome_offer_authentication.rs"]
mod welcome_offer_authentication;

#[path = "durability_tests/names.rs"]
mod names;

#[path = "durability_tests/name_wire.rs"]
mod name_wire;

#[path = "durability_tests/names_authority.rs"]
mod names_authority;
#[path = "durability_tests/names_handoff.rs"]
mod names_handoff;

#[path = "durability_tests/deletion.rs"]
mod deletion;

#[path = "durability_tests/previews.rs"]
mod previews;

#[path = "durability_tests/history.rs"]
pub(super) mod history;

#[path = "durability_tests/admission_binding.rs"]
mod admission_binding;

#[path = "durability_tests/admission_attacks.rs"]
mod admission_attacks;

#[path = "durability_tests/history_attachments.rs"]
mod history_attachments;

#[path = "durability_tests/history_transitions.rs"]
mod history_transitions;

#[path = "durability_tests/background.rs"]
mod background;

pub(super) struct Fixture {
    pub(super) store: Arc<Persistence>,
    pub(super) runtime: PrivateGroupRuntime,
    pub(super) id: String,
    directory: TempDirectory,
}

impl Fixture {
    fn refuse_data_publication(&self, message: &str) -> TestPublishFailureGuard {
        let channel = &self.runtime.groups.get(&self.id).unwrap().data_channel;
        fail_next_test_publish_on(channel, message)
    }

    fn empty() -> Self {
        drain_received_messages();
        let directory = TempDirectory::new("mosh-private-group-durable");
        let store = Arc::new(open_test_store(&directory.path().join("history.redb")));
        let attachments = Arc::new(AttachmentStore::new(directory.path()).unwrap());
        let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
        let runtime = PrivateGroupRuntime::from_shared(moss, attachments, Some(store.clone()));
        Self {
            store,
            runtime,
            id: String::new(),
            directory,
        }
    }

    pub(super) fn new() -> Self {
        let mut fixture = Self::empty();
        let _identity = crate::account_key::replace_test_keystore(Some(fixture.store.clone()));
        fixture.id = fixture
            .runtime
            .create_group(CreateGroupRequest {
                label: Some("Durable Group".into()),
                display_name: "Alice".into(),
                listen_port: 42247,
                static_peer: None,
                org_pubkey: None,
            })
            .unwrap()
            .group_id;
        fixture
    }

    fn join(&mut self, invite: &str, display_name: &str) {
        let _identity = crate::account_key::replace_test_keystore(Some(self.store.clone()));
        self.id = self
            .runtime
            .join_group(JoinGroupRequest {
                invite_uri: invite.into(),
                display_name: display_name.into(),
                org_pubkey: None,
                listen_port: 42247,
                static_peer: None,
            })
            .unwrap()
            .group_id;
    }

    fn deliver_welcome(&mut self, admin: &mut MlsSessionCrypto) {
        let session = self.runtime.groups.get_mut(&self.id).unwrap();
        let key_package = session.crypto.key_package_bytes().unwrap();
        let outcome = admin.add_members(&[key_package.as_slice()]).unwrap();
        let welcome = ControlEnvelope::Welcome {
            member_routes: Vec::new(),
            room: None,
            admission_binding: None,
            group_id: self.id.clone(),
            for_participant_id: session.participant_id.clone(),
            from_fingerprint: admin.fingerprint(),
            welcome_b64: encode(&outcome.welcome_bytes),
            tree_b64: encode(&outcome.tree_bytes),
            commit_b64: encode(&outcome.commit_bytes),
        };
        inbox::deliver(MossReceivedMessage {
            channel: session.control_channel.clone(),
            payload: serde_json::to_vec(&welcome).unwrap(),
        });
    }

    pub(super) fn restart(&mut self) {
        let _identity = crate::account_key::replace_test_keystore(Some(self.store.clone()));
        let attachments = Arc::new(AttachmentStore::new(self.directory.path()).unwrap());
        let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
        self.runtime =
            PrivateGroupRuntime::from_shared(moss, attachments, Some(self.store.clone()));
        self.runtime.rehydrate();
    }

    fn rejoining() -> Self {
        let mut fixture = Self::empty();
        let mut admin = MlsSessionCrypto::new("Alice").unwrap();
        admin.create_group().unwrap();
        let invite = build_invite_uri(
            &admin.random_token("mesh").unwrap(),
            &admin.random_token("group").unwrap(),
            &admin.fingerprint(),
            &None,
        );
        fixture.join(&invite, "Bob");
        fixture.deliver_welcome(&mut admin);
        assert_eq!(fixture.runtime.poll(&fixture.id).unwrap().member_count, 2);

        let leaf = hex::encode(fixture.runtime.group_signer_public(&fixture.id).unwrap());
        let mesh_id = fixture.runtime.groups[fixture.id.as_str()].mesh_id.clone();
        let refused_close = fixture.store.refuse_record_writes(GROUP_HISTORY);
        assert!(fixture.runtime.close(&fixture.id).unwrap().closed);
        drop(refused_close);
        admin.remove_members_by_identity("Bob").unwrap();
        confirm_departure(&fixture.id, &mesh_id, &admin, &leaf);
        fixture.join(&invite, "Bob rejoined");
        fixture.deliver_welcome(&mut admin);
        fixture
    }

    fn assert_accepted_group_restores(&mut self) {
        // Restart before a pending retry: both rows must still describe the
        // last accepted join, even though this rejoin was refused.
        self.restart();
        let recovered = self
            .runtime
            .poll(&self.id)
            .expect("refused rejoin must preserve a restorable accepted group");
        assert_eq!(recovered.member_count, 2);
        assert_eq!(recovered.display_name, "Bob");
    }
}

fn assert_attachment(snapshot: &GroupSnapshot, attachment_id: &str) {
    assert_eq!(
        snapshot.messages[0]
            .attachment
            .as_ref()
            .unwrap()
            .attachment_id,
        attachment_id
    );
}

#[test]
fn refused_attachment_history_keeps_poll_and_list_available_until_repair() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut fixture = Fixture::new();
    let fault = fixture.store.refuse_message_writes(GROUP_HISTORY);
    let send = |fixture: &mut Fixture| {
        fixture.runtime.send_attachment(
            &fixture.id,
            "durable.txt".into(),
            "text/plain".into(),
            b"published attachment".to_vec(),
            None,
            None,
        )
    };
    assert!(matches!(
        send(&mut fixture),
        Err(PrivateGroupError::Persistence(_))
    ));
    assert!(fixture
        .runtime
        .poll(&fixture.id)
        .unwrap()
        .messages
        .is_empty());
    assert!(fixture.runtime.list().unwrap().groups[0]
        .messages
        .is_empty());
    drop(fault);
    let sent = send(&mut fixture).unwrap();
    assert_attachment(
        &fixture.runtime.poll(&fixture.id).unwrap(),
        &sent.attachment_id,
    );
    assert_eq!(
        fixture
            .store
            .list_group_messages(&fixture.id)
            .unwrap()
            .len(),
        1
    );
    fixture.restart();
    assert_attachment(
        &fixture.runtime.poll(&fixture.id).unwrap(),
        &sent.attachment_id,
    );
}

#[test]
fn refused_rejoin_record_keeps_the_last_accepted_group_restorable() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut fixture = Fixture::rejoining();
    let refused_record = fixture.store.refuse_record_writes(GROUP_HISTORY);
    let volatile = fixture.runtime.poll(&fixture.id).unwrap();
    assert_eq!(volatile.display_name, "Bob rejoined");
    drop(refused_record);
    fixture.assert_accepted_group_restores();
}

#[test]
fn refused_rejoin_snapshot_rolls_back_the_new_group_record() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut fixture = Fixture::rejoining();
    let refused_snapshot = fixture.store.refuse_group_snapshot_writes();
    let volatile = fixture.runtime.poll(&fixture.id).unwrap();
    assert_eq!(volatile.display_name, "Bob rejoined");
    drop(refused_snapshot);
    fixture.assert_accepted_group_restores();
}

#[test]
fn refused_storage_does_not_publish_and_retains_a_deliberate_retry() {
    let _lock = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut fixture = Fixture::new();
    let fault = fixture.store.refuse_message_writes(GROUP_HISTORY);
    let _publication = fixture.refuse_data_publication("publication was deferred");
    let error = fixture
        .runtime
        .send(&fixture.id, "durable first".into())
        .unwrap_err();
    assert!(matches!(error, PrivateGroupError::Persistence(_)));
    drop(fault);
    let snapshot = fixture.runtime.poll(&fixture.id).unwrap();
    assert_eq!(
        snapshot.messages[0].delivery_status,
        Some(MessageDeliveryStatus::Failed)
    );
    let message_id = snapshot.messages[0].message_id.clone().unwrap();
    let deferred = fixture
        .runtime
        .retry_message(&fixture.id, &message_id)
        .unwrap();
    assert_eq!(deferred.delivery_status, MessageDeliveryStatus::Failed);
    assert!(deferred
        .delivery_error
        .as_deref()
        .unwrap()
        .contains("publication was deferred"));
    let sent = fixture
        .runtime
        .retry_message(&fixture.id, &message_id)
        .unwrap();
    assert_eq!(sent.delivery_status, MessageDeliveryStatus::Sent);
    assert!(fixture
        .store
        .get_outbound_attempt(GROUP_HISTORY.outbound_scope, &fixture.id, &message_id)
        .unwrap()
        .is_none());
}

/// `by` telling a group's room that its tree has dropped the leaf of
/// `signer`: what ends the leaver's held notice.
pub(crate) fn confirm_departure(
    group_id: &str,
    mesh_id: &str,
    by: &MlsSessionCrypto,
    signer: &str,
) {
    let channel = format!("{CONTROL_CHANNEL_PREFIX}{group_id}");
    let answer = ControlEnvelope::Departed {
        group_id: group_id.to_string(),
        signer: signer.to_string(),
    };
    let context = OrgContext {
        org_pubkey: "",
        mesh_id,
        channel_kind: &channel,
    };
    let identity = SigningKey::from_bytes(&[6; 32]);
    let payload = serde_json::to_vec(&answer).unwrap();
    let proof = crate::sender_auth::SenderProof::sign(&identity, by, &context, payload).unwrap();
    let payload = serde_json::to_vec(&proof).unwrap();
    inbox::deliver(MossReceivedMessage { channel, payload });
}
