//! A Mosh+ device refills its fast-relay tokens (MOSH-180): the request it
//! hands the app proves a current certificate and that this device belongs
//! to the account, and the tokens it keeps are each handed out once.
#[path = "support/temp_directory.rs"]
mod temp_directory;

use base64::{engine::general_purpose::STANDARD, Engine};
use blind_rsa_signatures::pbrsa::{
    PartiallyBlindKeyPairSha384PSSDeterministic as PlusKeyPair,
    PartiallyBlindSecretKeySha384PSSDeterministic as PlusKey,
};
use blind_rsa_signatures::SecretKeySha384PSSDeterministic as TokenKey;
use ed25519_dalek::{Signature, VerifyingKey};
use mosh_core::device_link::identity::DeviceIdentity;
use mosh_core::{persistence::Persistence, plus::PlusRuntime};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use temp_directory::TempDirectory;

const NOW: u64 = 1_700_000_000_000;
const EXPIRY: u64 = 1_800_057_600_000;
/// This installation's account id.
const LOCAL: &str = "0101010101010101010101010101010101010101010101010101010101010101";

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn token_vector() -> Value {
    fixture(include_str!("fixtures/rfc9578-type2-vector.json"))
}

/// The token issuer's public key as builds pin it.
fn token_issuer() -> String {
    STANDARD.encode(hex::decode(token_vector()["pkI"].as_str().unwrap()).unwrap())
}

/// A device whose account holds Mosh+ until `EXPIRY`.
fn plus_device(directory: &TempDirectory) -> PlusRuntime {
    let store =
        Arc::new(Persistence::open_with_dek(&directory.path().join("device"), [7; 32]).unwrap());
    let identity = DeviceIdentity::open(store.clone(), LOCAL).unwrap();
    let account = identity.roster().user_id();
    let ietf = fixture(include_str!("fixtures/ietf-draft02-public-test-key.json"));
    let sk = PlusKey::from_der(
        &STANDARD
            .decode(ietf["pkcs8_b64"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let plus = PlusKeyPair {
        pk: sk.public_key().unwrap(),
        sk,
    };
    let public_key = STANDARD.encode(plus.pk.to_der().unwrap());
    let mut device = PlusRuntime::open(store, account, &public_key).unwrap();
    device.save_order(&order(), NOW).unwrap();
    let blinded = STANDARD.decode(device.prepare_issuance().unwrap()).unwrap();
    let metadata = format!("mosh-plus-devnet-v1\0mosh-plus-30d\0{EXPIRY}");
    let derived = plus
        .derive_key_pair_for_metadata(metadata.as_bytes())
        .unwrap();
    let signature = derived.sk.blind_sign(blinded).unwrap();
    device
        .complete_issuance(&STANDARD.encode(signature.0), NOW)
        .unwrap();
    device
}

/// What the token issuer checks of a request, short of the certificate
/// itself: the device that signed it belongs to the certificate's account.
/// Answers the blinded messages to sign.
fn proven_requests(request: &Value) -> Vec<Vec<u8>> {
    let account = request["certificate"]["account_id"].as_str().unwrap();
    let delegation = &request["delegation"];
    assert_eq!(delegation["root"], account);
    assert_eq!(
        delegation["delegations"],
        json!([]),
        "a root device delegates to no one"
    );
    let requests: Vec<Vec<u8>> = request["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| STANDARD.decode(r.as_str().unwrap()).unwrap())
        .collect();
    let digest = requests
        .iter()
        .fold(Sha256::new(), |h, r| h.chain_update(r))
        .finalize();
    let signed = [b"mosh-fast-tokens-v1\0".as_slice(), &digest].concat();
    let key: [u8; 32] = hex::decode(account).unwrap().try_into().unwrap();
    let signature: [u8; 64] = hex::decode(request["signature"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    VerifyingKey::from_bytes(&key)
        .unwrap()
        .verify_strict(&signed, &Signature::from_bytes(&signature))
        .expect("the device's signature covers the batch");
    requests
}

fn sign_batch(requests: &[Vec<u8>]) -> String {
    let key = TokenKey::from_pem(token_vector()["skI_pem"].as_str().unwrap()).unwrap();
    let responses: Vec<String> = requests
        .iter()
        .map(|r| STANDARD.encode(key.blind_sign(&r[3..]).unwrap().0))
        .collect();
    json!({ "responses": responses }).to_string()
}

#[test]
fn a_plus_device_refills_and_hands_each_token_out_once() {
    let directory = TempDirectory::new("mosh-plus-fast-tokens");
    let mut device = plus_device(&directory);
    let request: Value = fixture(
        &device
            .prepare_fast_tokens(&token_issuer(), 4, LOCAL, NOW)
            .unwrap(),
    );
    let requests = proven_requests(&request);
    assert_eq!(requests.len(), 4);

    let again: Value = fixture(
        &device
            .prepare_fast_tokens(&token_issuer(), 4, LOCAL, NOW)
            .unwrap(),
    );
    assert_eq!(
        again["requests"], request["requests"],
        "a batch in flight is asked for again"
    );

    assert_eq!(
        device
            .complete_fast_tokens(&token_issuer(), &sign_batch(&requests))
            .unwrap(),
        4
    );
    let first = device.take_fast_tokens(2).unwrap();
    let second = device.take_fast_tokens(2).unwrap();
    assert!(first.iter().all(|token| !second.contains(token)));
    assert!(device.take_fast_tokens(2).is_none());
    assert_eq!(device.fast_token_stock(), 0);
}

#[test]
fn a_device_without_a_current_certificate_asks_for_no_tokens() {
    let directory = TempDirectory::new("mosh-plus-fast-tokens-expired");
    let mut device = plus_device(&directory);
    assert!(device
        .prepare_fast_tokens(&token_issuer(), 4, LOCAL, EXPIRY)
        .is_err());
}

fn order() -> String {
    json!({
        "id": "test-purchase", "network": "solana-devnet", "product": "mosh-plus-30d",
        "mint": "So11111111111111111111111111111111111111112",
        "recipient": "11111111111111111111111111111111", "amount_atomic": "1000000001",
        "reference": "So11111111111111111111111111111111111111112", "status": "paid",
        "access_token": "test-only-purchase-capability-123456789",
        "expires_at_ms": EXPIRY,
        "payment_uri": "solana:11111111111111111111111111111111?amount=1.000000001&spl-token=So11111111111111111111111111111111111111112&reference=So11111111111111111111111111111111111111112"
    })
    .to_string()
}
