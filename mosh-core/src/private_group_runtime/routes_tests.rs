//! A group is judged only by members whose claims prove who they are: a
//! leaf without a valid claim keeps the group anonymous.

use super::*;
use crate::moss_ffi::{MossFfiRuntime, MOSS_TEST_LOCK};
use crate::test_temp_directory::TempDirectory;

struct Group {
    runtime: PrivateGroupRuntime,
    id: String,
    dane: MlsSessionCrypto,
    _files: TempDirectory,
}

impl Group {
    /// A group this runtime created, with Dane admitted at a leaf of his own.
    fn with_dane() -> Self {
        let files = TempDirectory::new("mosh-group-routes");
        let attachments = Arc::new(AttachmentStore::new(files.path()).unwrap());
        let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
        let mut runtime = PrivateGroupRuntime::from_shared(moss, attachments, None);
        let id = runtime
            .create_group(CreateGroupRequest {
                label: None,
                display_name: "Mia".into(),
                listen_port: 0,
                static_peer: None,
                org_pubkey: None,
            })
            .unwrap()
            .group_id;
        let mut dane = MlsSessionCrypto::new("dane").unwrap();
        let session = runtime.groups.get_mut(&id).unwrap();
        let package = dane.key_package_bytes().unwrap();
        let added = session.crypto.add_members(&[package.as_slice()]).unwrap();
        dane.join_welcome(&added.welcome_bytes, &added.tree_bytes)
            .unwrap();
        Self {
            runtime,
            id,
            dane,
            _files: files,
        }
    }

    fn session(&mut self) -> &mut GroupSession {
        self.runtime.groups.get_mut(&self.id).unwrap()
    }

    /// The session and Dane's leaf, borrowed together.
    fn with_leaf(&mut self) -> (&mut GroupSession, &MlsSessionCrypto) {
        (self.runtime.groups.get_mut(&self.id).unwrap(), &self.dane)
    }
}

/// `account`'s claim that it answers at `onion` on Moss, signed at `leaf`.
fn claim(
    session: &GroupSession,
    account: &SigningKey,
    leaf: &MlsSessionCrypto,
    onion: u8,
) -> SenderProof {
    let onion = OnionAddress::from_bytes([onion; 32]);
    let payload = serde_json::to_vec(&(DOMAIN, onion, false, 1_u64)).unwrap();
    SenderProof::sign(account, leaf, &session.route_context(), payload).unwrap()
}

#[test]
fn a_member_without_a_claim_keeps_the_group_unjudged() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut group = Group::with_dane();
    assert!(!group.session().room_members().complete);

    let dane_account = SigningKey::from_bytes(&[5; 32]);
    let (session, dane) = group.with_leaf();
    let proof = claim(session, &dane_account, dane, 9);
    session.accept_routes(&[proof]);

    let members = group.session().room_members();
    assert!(members.complete);
    assert_eq!(
        members.members,
        [RoomMember::new(
            AccountId::of_signer(&dane_account),
            Some(OnionAddress::from_bytes([9; 32])),
        )]
    );
}

#[test]
fn a_claim_signed_at_a_leaf_outside_the_tree_names_no_member() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut group = Group::with_dane();
    let stranger = MlsSessionCrypto::new("stranger").unwrap();
    let session = group.session();
    let proof = claim(session, &SigningKey::from_bytes(&[6; 32]), &stranger, 1);

    session.accept_routes(&[proof]);

    let members = session.room_members();
    assert!(!members.complete);
    assert!(members.members.is_empty());
}

/// `account`'s claim at `leaf` that it is `off_moss`, as signed at `at_ms`.
fn route_claim(
    session: &GroupSession,
    account: &SigningKey,
    leaf: &MlsSessionCrypto,
    off_moss: bool,
    at_ms: u64,
) -> SenderProof {
    let onion = OnionAddress::from_bytes([9; 32]);
    let payload = serde_json::to_vec(&(DOMAIN, onion, off_moss, at_ms)).unwrap();
    SenderProof::sign(account, leaf, &session.route_context(), payload).unwrap()
}

// Members pass on every claim they hold, so one arriving late must not undo
// what its member said since.
#[test]
fn an_older_claim_passed_on_late_keeps_the_newer_route() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut group = Group::with_dane();
    let dane_account = SigningKey::from_bytes(&[5; 32]);
    let (session, dane) = group.with_leaf();
    let newer = route_claim(session, &dane_account, dane, true, 2);
    let older = route_claim(session, &dane_account, dane, false, 1);

    session.accept_routes(&[newer, older]);

    let members = group.session().room_members();
    assert!(members.members[0].off_moss);
}
