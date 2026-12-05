//! The token issuer (mosh-wake) checks a linked device's delegation from
//! its own reading of the bytes this crate signs. This fixture pins those
//! bytes: Ed25519 signs deterministically, so a change to how a delegation
//! or a refill signature is built shows up here before it breaks issuance.
use crate::device_link::account_certificate::AccountCertificate;
use ed25519_dalek::{Signer, SigningKey};

#[test]
fn a_linked_device_s_refill_proof_matches_the_issuer_fixture() {
    let root = SigningKey::from_bytes(&[1; 32]);
    let device = SigningKey::from_bytes(&[2; 32]);
    let delegation = AccountCertificate::root(&root)
        .issue(&hex::encode(device.verifying_key().as_bytes()), &root)
        .unwrap();
    let digest = [9; 32];
    let signed = [super::fast_wallet::REQUEST_LABEL, &digest].concat();
    let actual = serde_json::json!({
        "delegation": delegation,
        "digest": hex::encode(digest),
        "signature": hex::encode(device.sign(&signed).to_bytes()),
    });
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/fast-token-linked-delegation.json"
    ))
    .unwrap();
    assert_eq!(actual, fixture, "{actual}");
}
