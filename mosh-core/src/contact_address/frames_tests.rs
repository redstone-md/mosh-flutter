use super::super::limits::{FRAME_BYTES_MAX, TEXT_BYTES_MAX};
use super::*;
use crate::account_id::AccountId;

struct Opener {
    moss: SigningKey,
    request_key: SigningKey,
    reply_private: Vec<u8>,
    reply_key: [u8; 32],
}

fn opener(seed: u8) -> Opener {
    let (reply_private, reply_key) = keys::reply_key_pair(&[seed; 32]);
    Opener {
        moss: SigningKey::from_bytes(&[seed.wrapping_add(1); 32]),
        request_key: SigningKey::from_bytes(&[seed.wrapping_add(2); 32]),
        reply_private,
        reply_key,
    }
}

fn intro(opener: &Opener, address: &AddressKeys) -> RequestIntro {
    let request_id = [9; 16];
    let request_key = opener.request_key.verifying_key().to_bytes();
    let payload = proof_payload(
        &address.address_public(),
        &request_id,
        &opener.reply_key,
        &request_key,
        "Боря",
    );
    let room = address.route().room();
    RequestIntro {
        request_id,
        opener: AccountId::of_key(&opener.moss.verifying_key()),
        name: "Боря".into(),
        reply_key: opener.reply_key,
        request_key,
        proof: org_envelope::sign(&opener.moss, &proof_context(&room), &payload).sig,
        met: None,
    }
}

fn sealed(frame: &OpenerFrame, key: &SigningKey, address: &AddressKeys) -> Vec<u8> {
    seal_opener(frame, key, &address.address_public(), &address.seal_public).unwrap()
}

#[test]
fn the_owner_opens_a_proven_request_and_the_opener_opens_its_reply() {
    let address = AddressKeys::derive(&[1; 32]);
    let opener = opener(20);
    let frame = OpenerFrame::Request(intro(&opener, &address));
    let (opened, signed) =
        open_opener(&address, &sealed(&frame, &opener.request_key, &address)).unwrap();
    assert_eq!(opened, frame);
    let OpenerFrame::Request(intro) = &opened else {
        unreachable!()
    };
    verify_opener(
        &opened,
        signed,
        &intro.request_key,
        &address.address_public(),
    )
    .unwrap();
    let reply = OwnerFrame::Ack {
        request_id: intro.request_id,
        frame_id: REQUEST_FRAME_ID.into(),
        met: Some([7; 16]),
    };
    let bytes = seal_owner(&reply, &address, &opener.reply_key).unwrap();
    assert_eq!(
        open_owner(&bytes, &opener.reply_private, &address.address_public()).unwrap(),
        reply
    );
}

#[test]
fn a_request_with_a_borrowed_account_or_another_request_key_is_refused() {
    let address = AddressKeys::derive(&[1; 32]);
    let opener = opener(20);
    let mut borrowed = intro(&opener, &address);
    borrowed.opener = AccountId::of_key(&SigningKey::from_bytes(&[77; 32]).verifying_key());
    let frame = OpenerFrame::Request(borrowed.clone());
    let (opened, signed) =
        open_opener(&address, &sealed(&frame, &opener.request_key, &address)).unwrap();
    assert!(verify_opener(
        &opened,
        signed,
        &borrowed.request_key,
        &address.address_public()
    )
    .is_err());
    let text = OpenerFrame::Text {
        request_id: borrowed.request_id,
        text: RequestText {
            message_id: "m1".into(),
            body: "привет".into(),
            sent_at_ms: 5,
        },
    };
    let stranger = SigningKey::from_bytes(&[78; 32]);
    let (opened, signed) = open_opener(&address, &sealed(&text, &stranger, &address)).unwrap();
    assert!(verify_opener(
        &opened,
        signed,
        &borrowed.request_key,
        &address.address_public()
    )
    .is_err());
}

#[test]
fn frames_do_not_cross_addresses_or_requests() {
    let elsewhere = opener(30);
    let address = AddressKeys::derive(&[1; 32]);
    let other = AddressKeys::derive(&[2; 32]);
    let opener = opener(20);
    let frame = OpenerFrame::Request(intro(&opener, &address));
    assert!(open_opener(&other, &sealed(&frame, &opener.request_key, &address)).is_err());
    let reply = OwnerFrame::Invite {
        request_id: [9; 16],
        invite_uri: "mosh://invite/x".into(),
    };
    let forged = seal_owner(&reply, &other, &opener.reply_key).unwrap();
    assert!(open_owner(&forged, &opener.reply_private, &address.address_public()).is_err());
    let bytes = seal_owner(&reply, &address, &opener.reply_key).unwrap();
    assert!(open_owner(&bytes, &elsewhere.reply_private, &address.address_public()).is_err());
}

#[test]
fn a_text_at_the_byte_limit_fits_in_one_frame() {
    let address = AddressKeys::derive(&[1; 32]);
    let opener = opener(20);
    let text = OpenerFrame::Text {
        request_id: [9; 16],
        text: RequestText {
            message_id: crate::message_id::occurrence_id("message"),
            body: "ж".repeat(TEXT_BYTES_MAX / 2),
            sent_at_ms: u64::MAX,
        },
    };
    let bytes = sealed(&text, &opener.request_key, &address);
    assert!(bytes.len() <= FRAME_BYTES_MAX, "{} bytes", bytes.len());
    assert_eq!(open_opener(&address, &bytes).unwrap().0, text);
}
