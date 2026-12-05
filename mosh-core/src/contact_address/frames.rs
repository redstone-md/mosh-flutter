//! Frames on a contact route (ADR 0056, "Before Accept").
//!
//! An opener's frame is signed by its one-time request key and sealed to
//! the address's sealing key. An owner's reply is signed by the address key
//! and sealed to the request's reply key. Both bind the address key as HPKE
//! `info`, so a frame cannot move to another address.
use super::keys::{self, AddressKeys, Route};
use crate::org_envelope::{self, OrgContext, OrgSigned};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

/// One text written before Accept, with the identity it keeps in the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RequestText {
    pub message_id: String,
    pub body: String,
    pub sent_at_ms: u64,
}

/// What an opener sends on the request channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum OpenerFrame {
    Request(RequestIntro),
    Text {
        request_id: [u8; 16],
        text: RequestText,
    },
    /// The opener withdrew the request. It carries the request's intro, so
    /// an owner device that never held the request can still check that
    /// its opener sent it.
    Withdraw(RequestIntro),
}

/// The first frame of a request: who asks and where to answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RequestIntro {
    pub request_id: [u8; 16],
    pub opener: crate::account_id::AccountId,
    pub name: String,
    pub reply_key: [u8; 32],
    pub request_key: [u8; 32],
    /// The opener's Moss identity signature over the fields above and the
    /// address key, so the owner learns an account the opener holds.
    pub proof: Vec<u8>,
    /// The secret of the QR the opener's camera read (`meeting.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub met: Option<super::MeetingSecret>,
}

/// What an owner sends on a request's reply channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum OwnerFrame {
    /// Some owner device stored the frame with this id.
    Ack {
        request_id: [u8; 16],
        frame_id: String,
        /// For a request that brought back the secret of a QR this device
        /// shows: the value the code both screens show is drawn with
        /// (`meeting.rs`), so nobody can pick a request whose code matches.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        met: Option<[u8; 16]>,
    },
    /// The owner accepted; the invitation admits only the opener.
    Invite {
        request_id: [u8; 16],
        invite_uri: String,
    },
}

impl OwnerFrame {
    pub fn request_id(&self) -> [u8; 16] {
        match self {
            Self::Ack { request_id, .. } | Self::Invite { request_id, .. } => *request_id,
        }
    }
}

/// The id an acknowledgement names for an opener frame.
pub(crate) const REQUEST_FRAME_ID: &str = "request";
pub(crate) const WITHDRAW_FRAME_ID: &str = "withdraw";

impl OpenerFrame {
    pub fn request_id(&self) -> [u8; 16] {
        match self {
            Self::Request(intro) | Self::Withdraw(intro) => intro.request_id,
            Self::Text { request_id, .. } => *request_id,
        }
    }

    pub fn frame_id(&self) -> &str {
        match self {
            Self::Request(_) => REQUEST_FRAME_ID,
            Self::Text { text, .. } => &text.message_id,
            Self::Withdraw(_) => WITHDRAW_FRAME_ID,
        }
    }
}

/// A signed frame as sealed: the 64-byte Ed25519 signature, then the JSON
/// body. Raw bytes keep a text at the 2,000-byte limit inside one 4 KiB
/// frame.
struct Signed {
    body: Vec<u8>,
    signature: Vec<u8>,
}

const SIGNATURE_BYTES: usize = 64;

impl Signed {
    fn to_bytes(&self) -> Vec<u8> {
        [self.signature.as_slice(), &self.body].concat()
    }

    fn parse(mut bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() < SIGNATURE_BYTES {
            return Err("signed frame too short".into());
        }
        let body = bytes.split_off(SIGNATURE_BYTES);
        Ok(Self {
            body,
            signature: bytes,
        })
    }
}

fn context<'a>(room: &'a str, kind: &'a str) -> OrgContext<'a> {
    OrgContext {
        org_pubkey: "",
        mesh_id: room,
        channel_kind: kind,
    }
}

const FRAME: &str = "contact-frame-v1";
const REPLY: &str = "contact-reply-v1";
const REQUEST: &str = "contact-request-v1";

/// The bytes an opener's Moss identity signs for its request.
pub(crate) fn proof_payload(
    address_key: &[u8; 32],
    request_id: &[u8; 16],
    reply_key: &[u8; 32],
    request_key: &[u8; 32],
    name: &str,
) -> Vec<u8> {
    let mut payload = Vec::with_capacity(112 + name.len());
    payload.extend(request_id);
    payload.extend(address_key);
    payload.extend(reply_key);
    payload.extend(request_key);
    payload.extend(name.as_bytes());
    payload
}

/// The context the opener's Moss identity signs its request in.
pub(crate) fn proof_context(room: &str) -> OrgContext<'_> {
    context(room, REQUEST)
}

/// Seals an opener frame to the address in `route`.
pub(crate) fn seal_opener(
    frame: &OpenerFrame,
    request_key: &SigningKey,
    address_key: &[u8; 32],
    seal_key: &[u8; 32],
) -> Result<Vec<u8>, String> {
    let room = Route::of(address_key).room();
    let signed = sign(request_key, &context(&room, FRAME), frame)?;
    keys::seal(seal_key, address_key, &signed)
}

/// Opens an opener frame. Its signature is checked by [`verify_opener`]
/// once the owner knows which request key applies.
pub(crate) fn open_opener(
    address: &AddressKeys,
    sealed: &[u8],
) -> Result<(OpenerFrame, OrgSigned), String> {
    let signed = Signed::parse(address.open(sealed)?)?;
    let frame = decode(&signed.body)?;
    Ok((
        frame,
        OrgSigned {
            payload: signed.body,
            peer_id: String::new(),
            sig: signed.signature,
        },
    ))
}

/// Checks an opener frame's signature by `request_key`, and for a request
/// or a withdrawal also the Moss identity proof of its opener.
pub(crate) fn verify_opener(
    frame: &OpenerFrame,
    signed: OrgSigned,
    request_key: &[u8; 32],
    address_key: &[u8; 32],
) -> Result<(), String> {
    match frame {
        OpenerFrame::Request(intro) | OpenerFrame::Withdraw(intro) => {
            verify_intro(intro, signed, request_key, address_key)
        }
        OpenerFrame::Text { .. } => verify_signature(signed, request_key, address_key),
    }
}

/// Checks the signature by `request_key` of a frame carrying `intro`, and
/// the Moss identity proof `intro` holds.
pub(crate) fn verify_intro(
    intro: &RequestIntro,
    signed: OrgSigned,
    request_key: &[u8; 32],
    address_key: &[u8; 32],
) -> Result<(), String> {
    verify_signature(signed, request_key, address_key)?;
    let proof = OrgSigned {
        payload: proof_payload(
            address_key,
            &intro.request_id,
            &intro.reply_key,
            &intro.request_key,
            &intro.name,
        ),
        peer_id: intro.opener.to_string(),
        sig: intro.proof.clone(),
    };
    let room = Route::of(address_key).room();
    org_envelope::verify(&proof, &proof_context(&room)).map_err(|error| error.to_string())
}

fn verify_signature(
    mut signed: OrgSigned,
    request_key: &[u8; 32],
    address_key: &[u8; 32],
) -> Result<(), String> {
    let room = Route::of(address_key).room();
    signed.peer_id = hex::encode(request_key);
    org_envelope::verify(&signed, &context(&room, FRAME)).map_err(|error| error.to_string())
}

/// Seals an owner reply to one request's reply key.
pub(crate) fn seal_owner(
    frame: &OwnerFrame,
    address: &AddressKeys,
    reply_key: &[u8; 32],
) -> Result<Vec<u8>, String> {
    let room = address.route().room();
    let signed = sign(&address.sign, &context(&room, REPLY), frame)?;
    keys::seal(reply_key, &address.address_public(), &signed)
}

/// Opens and verifies an owner reply with the request's reply secret.
pub(crate) fn open_owner(
    sealed: &[u8],
    reply_private: &[u8],
    address_key: &[u8; 32],
) -> Result<OwnerFrame, String> {
    let signed = Signed::parse(keys::open(reply_private, address_key, sealed)?)?;
    let room = Route::of(address_key).room();
    org_envelope::verify(
        &OrgSigned {
            payload: signed.body.clone(),
            peer_id: hex::encode(address_key),
            sig: signed.signature,
        },
        &context(&room, REPLY),
    )
    .map_err(|error| error.to_string())?;
    decode(&signed.body)
}

fn sign<T: Serialize>(
    key: &SigningKey,
    context: &OrgContext,
    frame: &T,
) -> Result<Vec<u8>, String> {
    let body = serde_json::to_vec(frame).map_err(|error| error.to_string())?;
    let signature = org_envelope::sign(key, context, &body).sig;
    Ok(Signed { body, signature }.to_bytes())
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "frames_tests.rs"]
mod tests;
