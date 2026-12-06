//! Fast-relay tokens at the protocol level: what the issuer sees when it
//! signs a batch must not let it name the account behind a token a relay
//! later redeems.
use super::fast_tokens::{FastToken, FastTokenIssuer, TokenBatch};
use base64::{engine::general_purpose::STANDARD, Engine};
use blind_rsa_signatures::{BlindSignature, SecretKeySha384PSSDeterministic as SecretKey};
use sha2::{Digest, Sha256};

fn vector() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../tests/fixtures/rfc9578-type2-vector.json"
    ))
    .unwrap()
}

fn hex_field(name: &str) -> Vec<u8> {
    hex::decode(vector()[name].as_str().unwrap()).unwrap()
}

/// The RFC's public test key, standing in for the issuer.
fn issuer_key() -> SecretKey {
    SecretKey::from_pem(vector()["skI_pem"].as_str().unwrap()).unwrap()
}

fn pinned() -> FastTokenIssuer {
    FastTokenIssuer::new(&STANDARD.encode(hex_field("pkI"))).unwrap()
}

/// What the issuer keeps of one issuance: who asked, what it signed and
/// what it answered.
struct IssuerRecord {
    account: &'static str,
    blinded: Vec<Vec<u8>>,
    signed: Vec<Vec<u8>>,
}

/// Runs one issuance for `account` against `key` and answers the issuer's
/// record and the tokens the client finalized.
fn issue(
    account: &'static str,
    key: &SecretKey,
    count: usize,
) -> (IssuerRecord, Result<Vec<FastToken>, String>) {
    let batch = TokenBatch::prepare(&pinned(), count).unwrap();
    let blinded: Vec<Vec<u8>> = batch.requests().iter().map(|r| r[3..].to_vec()).collect();
    let signed: Vec<Vec<u8>> = blinded
        .iter()
        .map(|message| key.blind_sign(message).unwrap().0)
        .collect();
    let replies = signed.iter().map(|s| BlindSignature(s.clone())).collect();
    let tokens = batch.finalize(&pinned(), replies);
    let record = IssuerRecord {
        account,
        blinded,
        signed,
    };
    (record, tokens)
}

#[test]
fn the_pinned_key_names_the_rfc_vector_s_key_and_frames_its_request() {
    let issuer = pinned();
    let token = hex_field("token");
    let expected_id: [u8; 32] = Sha256::digest(hex_field("pkI")).into();
    assert_eq!(issuer.key_id(), expected_id);
    assert_eq!(&token[66..98], expected_id.as_slice());
    let request = hex_field("token_request");
    assert_eq!(issuer.request(&request[3..]), request);
}

#[test]
fn no_issuer_record_names_the_account_of_a_redeemed_token() {
    let key = issuer_key();
    let (alice, alice_tokens) = issue("alice", &key, 3);
    let (bob, bob_tokens) = issue("bob", &key, 3);
    let redeemed: Vec<FastToken> = [alice_tokens.unwrap(), bob_tokens.unwrap()].concat();
    assert_eq!(redeemed.len(), 6);
    for token in &redeemed {
        assert!(pinned().verify(token), "a finalized token does not verify");
        let bytes = token.as_bytes();
        for record in [&alice, &bob] {
            let seen = record.signed.iter().chain(&record.blinded);
            assert!(
                seen.clone().all(|value| value != &bytes[98..]),
                "the token's authenticator is what the issuer signed for {}",
                record.account
            );
            assert!(
                seen.clone().all(|value| !contains(value, &bytes[2..34])),
                "the issuer saw the token's nonce while serving {}",
                record.account
            );
            assert!(!contains(bytes, record.account.as_bytes()));
        }
    }
}

#[test]
fn a_batch_signed_with_any_key_but_the_pinned_one_is_refused() {
    let other = SecretKey::from_der(&issuer_key_for_one_account()).unwrap();
    let (_, tokens) = issue("alice", &other, 2);
    assert!(
        tokens.is_err(),
        "a key tagging one account's tokens was accepted"
    );
}

#[test]
fn a_batch_answered_out_of_order_or_short_is_refused() {
    let batch = TokenBatch::prepare(&pinned(), 2).unwrap();
    let key = issuer_key();
    let mut replies: Vec<BlindSignature> = batch
        .requests()
        .iter()
        .map(|r| key.blind_sign(&r[3..]).unwrap())
        .collect();
    replies.reverse();
    assert!(batch.finalize(&pinned(), replies.clone()).is_err());
    replies.pop();
    assert!(batch.finalize(&pinned(), replies).is_err());
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// A second RSA-2048 key: the Plus devnet test key, which is no token key.
fn issuer_key_for_one_account() -> Vec<u8> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/ietf-draft02-public-test-key.json"
    ))
    .unwrap();
    STANDARD
        .decode(fixture["pkcs8_b64"].as_str().unwrap())
        .unwrap()
}
