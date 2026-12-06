//! Secondary proof of the signed admission contract with real keys and redb.
use super::{
    admission::{verify_authorizer, verify_request},
    proof::{DevicePacket, IdentityClaim},
    types::*,
};
use crate::private_dm_runtime::tests::fresh_store;
use crate::{device_link::identity::DeviceIdentity, mls_crypto::MlsSessionCrypto};
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use std::path::PathBuf;

struct StoreDir(PathBuf);
impl Drop for StoreDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn identity() -> (StoreDir, DeviceIdentity) {
    let dir = std::env::temp_dir().join(format!("mosh-dm-authorization-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = fresh_store(&dir.join("history.redb"), [29; 32]);
    let peer_key = SigningKey::generate(&mut OsRng);
    let identity =
        DeviceIdentity::open(store, &hex::encode(peer_key.verifying_key().as_bytes())).unwrap();
    (StoreDir(dir), identity)
}

fn claim(identity: &DeviceIdentity, crypto: &MlsSessionCrypto) -> IdentityClaim {
    IdentityClaim::create(identity, "existing-dm", &crypto.signer_public(), "Alice").unwrap()
}

#[test]
fn identity_claim_binds_session_device_signer_name_and_roster() {
    let (_dir, identity) = identity();
    let crypto = MlsSessionCrypto::new(&identity.device().device_id).unwrap();
    let original = claim(&identity, &crypto);
    original.verify("existing-dm").unwrap();
    assert!(original.verify("another-dm").is_err());
    let mut changed = original.clone();
    changed.display_name = "Mallory".into();
    assert!(changed.verify("existing-dm").is_err());
    let mut changed = original.clone();
    changed.mls_signer = hex::encode(SigningKey::generate(&mut OsRng).verifying_key().as_bytes());
    assert!(changed.verify("existing-dm").is_err());
    let (_other_dir, other) = self::identity();
    let mut changed = original;
    changed.roster = other.roster().clone();
    assert!(changed.verify("existing-dm").is_err());
}

#[test]
fn admission_packets_reject_changed_content_recipient_and_missing_signatures() {
    let (_dir, identity) = identity();
    let message = DeviceMessage::Ack {
        session_id: "existing-dm".into(),
        request_id: "join-1".into(),
        epoch: 2,
    };
    let bytes = DevicePacket::seal(&identity, "receiver", message).unwrap();
    DevicePacket::open(&bytes, "receiver").unwrap();
    assert!(DevicePacket::open(&bytes, "other receiver").is_err());
    let mut changed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    changed["message"]["Ack"]["epoch"] = serde_json::json!(3);
    assert!(DevicePacket::open(&serde_json::to_vec(&changed).unwrap(), "receiver").is_err());
    changed["signature"] = serde_json::json!("");
    assert!(DevicePacket::open(&serde_json::to_vec(&changed).unwrap(), "receiver").is_err());
    assert!(DevicePacket::open(b"invalid", "receiver").is_err());
    assert!(DevicePacket::open(&vec![0; super::MAX_PACKET_BYTES + 1], "receiver").is_err());
}

#[test]
fn signed_key_package_must_use_the_authorized_device_identity_and_signer() {
    let (_dir, identity) = identity();
    let mut crypto = MlsSessionCrypto::new(&identity.device().device_id).unwrap();
    let request = JoinRequest {
        request_id: "join-1".into(),
        claim: claim(&identity, &crypto),
        key_package: crypto.key_package_bytes().unwrap(),
    };
    verify_request(&crypto, &request).unwrap();
    let mut other = MlsSessionCrypto::new(&identity.device().device_id).unwrap();
    let mut changed = request.clone();
    changed.key_package = other.key_package_bytes().unwrap();
    assert!(verify_request(&crypto, &changed).is_err());
    let mut wrong_identity = MlsSessionCrypto::new("a display name is not a device id").unwrap();
    changed.claim = claim(&identity, &wrong_identity);
    changed.key_package = wrong_identity.key_package_bytes().unwrap();
    assert!(verify_request(&crypto, &changed).is_err());
    changed.key_package = vec![0; 10];
    assert!(verify_request(&crypto, &changed).is_err());
}

#[test]
fn a_valid_self_signed_outsider_cannot_authorize_dm_admission() {
    let (_root_dir, root) = identity();
    let (_contact_dir, contact) = identity();
    let (_outsider_dir, outsider) = identity();
    let root_crypto = MlsSessionCrypto::new(&root.device().device_id).unwrap();
    let contact_crypto = MlsSessionCrypto::new(&contact.device().device_id).unwrap();
    let mut outsider_crypto = MlsSessionCrypto::new(&outsider.device().device_id).unwrap();
    let membership = DeviceMembership {
        topology: DmTopology {
            own_user_id: root.roster().user_id(),
            clients: vec![claim(&root, &root_crypto), claim(&contact, &contact_crypto)],
            rosters: vec![root.roster().clone(), contact.roster().clone()],
        },
        joining: None,
        delivery: None,
        receipt_targets: Default::default(),
        delivered_ids: Vec::new(),
        history_import: None,
        history_exports: Vec::new(),
        recovery: None,
        recovery_exports: Vec::new(),
        epoch_records: Vec::new(),
        removals: Vec::new(),
        revoked: false,
        pending_rosters: Vec::new(),
    };
    let admission = Admission {
        recovery_authorization: None,
        request: JoinRequest {
            request_id: "outsider-join".into(),
            claim: claim(&outsider, &outsider_crypto),
            key_package: outsider_crypto.key_package_bytes().unwrap(),
        },
        commit: Vec::new(),
        welcome: Vec::new(),
        tree: Vec::new(),
        group_id: Vec::new(),
        epoch: 2,
        topology: membership.topology.clone(),
    };
    // The outsider owns its genuine signing key; this is not a malformed signature.
    verify_request(&root_crypto, &admission.request).unwrap();
    assert!(verify_authorizer(
        &membership,
        outsider.device(),
        outsider.roster(),
        &admission
    )
    .is_err());
    assert!(verify_authorizer(&membership, root.device(), root.roster(), &admission).is_err());
}

#[test]
fn pinned_roster_rejects_rollback_and_third_user_and_checks_exact_leaf_set() {
    let (_root_dir, root) = identity();
    let (_linked_dir, linked) = identity();
    let (_contact_dir, contact) = identity();
    let root_crypto = MlsSessionCrypto::new(&root.device().device_id).unwrap();
    let contact_crypto = MlsSessionCrypto::new(&contact.device().device_id).unwrap();
    let mut topology = DmTopology {
        own_user_id: root.roster().user_id(),
        clients: vec![claim(&root, &root_crypto), claim(&contact, &contact_crypto)],
        rosters: vec![root.roster().clone(), contact.roster().clone()],
    };
    let signers = vec![
        hex::encode(root_crypto.signer_public()),
        hex::encode(contact_crypto.signer_public()),
    ];
    topology.validate("existing-dm", &signers).unwrap();
    let extended = root
        .roster()
        .extend(linked.device().clone(), &root.key())
        .unwrap();
    topology.update_roster(extended.clone()).unwrap();
    assert!(topology.update_roster(root.roster().clone()).is_err());
    assert!(topology.update_roster(linked.roster().clone()).is_err());
    assert_eq!(
        topology
            .roster(&root.roster().user_id())
            .unwrap()
            .digest()
            .unwrap(),
        extended.digest().unwrap()
    );
    assert!(topology.validate("another-dm", &signers).is_err());
    assert!(topology.validate("existing-dm", &signers[..1]).is_err());
}

// A device joining a chat takes in the clients its authorizer admitted after
// the offer it answered, but only ones a user's roster authorizes, and it
// keeps every client it was offered.
#[test]
fn a_joining_device_takes_in_only_admitted_clients_a_roster_authorizes() {
    let (_root_dir, root) = identity();
    let (_laptop_dir, mut laptop) = identity();
    let (_contact_dir, contact) = identity();
    let (_outsider_dir, outsider) = identity();
    let [root_crypto, laptop_crypto, contact_crypto, outsider_crypto] =
        [&root, &laptop, &contact, &outsider]
            .map(|identity| MlsSessionCrypto::new(&identity.device().device_id).unwrap());
    let offered = DmTopology {
        own_user_id: root.roster().user_id(),
        clients: vec![claim(&root, &root_crypto), claim(&contact, &contact_crypto)],
        rosters: vec![root.roster().clone(), contact.roster().clone()],
    };
    laptop.record.roster = root
        .roster()
        .extend(laptop.device().clone(), &root.key())
        .unwrap();
    let mut admitted = offered.clone();
    admitted.add_client(claim(&laptop, &laptop_crypto)).unwrap();
    let signer = |crypto: &MlsSessionCrypto| hex::encode(crypto.signer_public());

    let mut joined = offered.clone();
    joined.add_admitted_clients(&admitted).unwrap();
    let welcome = [&root_crypto, &laptop_crypto, &contact_crypto].map(signer);
    joined.validate("existing-dm", &welcome).unwrap();

    let mut outsider_added = admitted.clone();
    outsider_added
        .clients
        .push(claim(&outsider, &outsider_crypto));
    assert!(offered
        .clone()
        .add_admitted_clients(&outsider_added)
        .is_err());
    let mut flipped = admitted.clone();
    flipped.own_user_id = contact.roster().user_id();
    assert!(offered.clone().add_admitted_clients(&flipped).is_err());
    let mut contact_dropped = admitted;
    contact_dropped
        .clients
        .retain(|client| client.mls_signer != signer(&contact_crypto));
    let mut joined = offered.clone();
    joined.add_admitted_clients(&contact_dropped).unwrap();
    let welcome = [&root_crypto, &laptop_crypto].map(signer);
    assert!(joined.validate("existing-dm", &welcome).is_err());
}

#[test]
fn simultaneous_identity_initializers_keep_one_stored_identity() {
    let dir = std::env::temp_dir().join(format!("mosh-dm-init-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let _guard = StoreDir(dir.clone());
    let store = fresh_store(&dir.join("history.redb"), [29; 32]);
    let peer = hex::encode(SigningKey::generate(&mut OsRng).verifying_key().as_bytes());
    let identities = std::thread::scope(|scope| {
        let first = scope.spawn(|| DeviceIdentity::open(store.clone(), &peer).unwrap());
        let second = scope.spawn(|| DeviceIdentity::open(store.clone(), &peer).unwrap());
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!(identities.0.device(), identities.1.device());
    assert_eq!(
        DeviceIdentity::open(store.clone(), &peer).unwrap().device(),
        identities.0.device()
    );
}

// A device packet to a device no path reaches failed as "invalid DM device
// authorization", so the log blamed a signature for a missing connection.
#[test]
fn a_packet_to_an_unreachable_device_says_it_is_unreachable() {
    use crate::account_id::AccountId;
    use crate::private_dm_runtime::transport::memory::MemoryNet;
    use crate::private_dm_runtime::DmTransport;
    let (_dir, identity) = identity();
    let transport: std::sync::Arc<dyn DmTransport> = MemoryNet::new().endpoint("here");
    let message = DeviceMessage::Ack {
        session_id: "existing-dm".into(),
        request_id: "join-1".into(),
        epoch: 2,
    };

    let gone = AccountId::new("gone");
    let refused = super::runtime::send_packet(&transport, &identity, &gone, message)
        .unwrap_err()
        .to_string();

    assert!(refused.contains(super::NO_DEVICE_PEERS), "{refused}");
}
