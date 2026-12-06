use super::offers::SignedOffer;
use super::*;
use crate::message_deletion::MessageOrigin;
use crate::mls_crypto::MlsSessionCrypto;
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::SigningKey;

fn offered_invite(target: &str) -> (DmOffer, SigningKey) {
    let key = SigningKey::from_bytes(&[4; 32]);
    let peer = hex::encode(key.verifying_key().as_bytes());
    let mut crypto = MlsSessionCrypto::new("owner").unwrap();
    crypto.create_group().unwrap();
    let raw = format!(
        "mosh://invite?mesh=mesh&session=session&moss={peer}&target={target}#fp={}",
        crypto.fingerprint()
    );
    let uri =
        crate::private_dm_runtime::invite_ownership::sign_invite(&raw, &key, &crypto).unwrap();
    (
        DmOffers::mint("Paid sender".into(), peer, target.into(), uri),
        key,
    )
}

/// The wire frame of `offer`, signed with `key` and sealed to its target.
fn sealed(offer: &DmOffer, key: &SigningKey, sign: &DmOffer) -> Vec<u8> {
    let origin = MessageOrigin::sign(
        "channel-offer:plus-offers",
        &sign.offer_id,
        &sign.signing_bytes().unwrap(),
        key,
        None,
    )
    .unwrap();
    let plaintext = serde_json::to_vec(&SignedOffer {
        offer: offer.clone(),
        origin,
    })
    .unwrap();
    let sealed = pseudonym::seal_to(&offer.target_fingerprint, &plaintext).unwrap();
    serde_json::to_vec(&ChannelBlobEnvelope::DmOffer {
        target_fingerprint: offer.target_fingerprint.clone(),
        sealed: STANDARD.encode(sealed),
    })
    .unwrap()
}

#[test]
fn only_the_signed_offer_name_and_invite_can_represent_a_paid_author() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let native = Arc::new(MossFfiRuntime::load_default().unwrap());
    let mut runtime = ChannelRuntime::from_shared(native, temp_store(), None);
    let snapshot = runtime
        .join(JoinChannelRequest {
            name: "plus-offers".into(),
            display_name: "Receiver".into(),
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
    let (offer, key) = offered_invite(&snapshot.device_fingerprint);
    let mut forged = offer.clone();
    forged.from_device = "Forged name".into();
    let received = runtime
        .channel_mut("plus-offers")
        .unwrap()
        .handle_blob(sealed(&forged, &key, &offer));
    assert!(received.is_err());
    assert!(runtime.poll("plus-offers").unwrap().dm_offers.is_empty());

    runtime
        .channel_mut("plus-offers")
        .unwrap()
        .handle_blob(sealed(&offer, &key, &offer))
        .unwrap();
    let offers = runtime.poll("plus-offers").unwrap().dm_offers;
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].from_device, "Paid sender");
    assert_eq!(offers[0].authenticated, Some(true));
}
