//! Tokens for Moss fast relays (MOSH-180): Privacy Pass, publicly verifiable
//! token type 2 of RFC 9578 (blind RSA, 2048-bit). A Mosh+ device fetches a
//! batch ahead of time from the token issuer; a fast relay spends one per
//! route. The issuer signs blinded messages, so it never sees a token it
//! could recognise when a relay redeems it.
use base64::{engine::general_purpose::STANDARD, Engine};
use blind_rsa_signatures::{
    BlindMessage, BlindSignature, BlindingResult, DefaultRng, PublicKeySha384PSSDeterministic,
    Secret,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The issuer name in every token challenge. Fast relays pin the same.
pub const ISSUER_NAME: &str = "mosh-fast-relays";

const TOKEN_TYPE: [u8; 2] = [0, 2];
/// Where each part of a token's input starts: token_type || nonce ||
/// challenge_digest || token_key_id.
const NONCE_AT: usize = TOKEN_TYPE.len();
const DIGEST_AT: usize = NONCE_AT + 32;
const KEY_ID_AT: usize = DIGEST_AT + 32;
const INPUT_SIZE: usize = KEY_ID_AT + 32;
/// Where a token names its issuer's key id (RFC 9578).
pub(crate) const KEY_ID: std::ops::Range<usize> = KEY_ID_AT..INPUT_SIZE;
const KEY_SIZE: usize = 256;
/// The size of one token on the wire.
pub const TOKEN_SIZE: usize = INPUT_SIZE + KEY_SIZE;
/// The most tokens one batch asks for.
pub const MAX_BATCH: usize = 32;

/// The pinned token issuer: its public key and the key id tokens carry.
pub struct FastTokenIssuer {
    key: PublicKeySha384PSSDeterministic,
    key_id: [u8; 32],
}

impl FastTokenIssuer {
    /// Pins the issuer key, base64 of its Issuer Public Key encoding
    /// (RFC 9578 §8.2.2), as build configuration names it.
    pub fn new(encoded_b64: &str) -> Result<Self, String> {
        let encoded = STANDARD
            .decode(encoded_b64.trim())
            .map_err(|_| "invalid fast token issuer key")?;
        let key = PublicKeySha384PSSDeterministic::from_spki(&encoded)
            .map_err(|_| "invalid fast token issuer key")?;
        if key.components().n().len() != KEY_SIZE {
            return Err("fast token issuer key must be RSA-2048".into());
        }
        Ok(Self {
            key,
            key_id: Sha256::digest(&encoded).into(),
        })
    }

    pub fn key_id(&self) -> [u8; 32] {
        self.key_id
    }

    /// A TokenRequest for `blinded`: type, truncated key id, blinded message.
    pub fn request(&self, blinded: &[u8]) -> Vec<u8> {
        [&TOKEN_TYPE[..], &[self.key_id[31]], blinded].concat()
    }

    /// Whether `token` is this issuer's for the fast relays' challenge.
    pub fn verify(&self, token: &FastToken) -> bool {
        let (input, authenticator) = token.0.split_at(INPUT_SIZE);
        input[..NONCE_AT] == TOKEN_TYPE
            && input[DIGEST_AT..KEY_ID_AT] == challenge_digest()
            && input[KEY_ID] == self.key_id
            && self
                .key
                .verify(
                    &blind_rsa_signatures::Signature(authenticator.to_vec()),
                    None,
                    input,
                )
                .is_ok()
    }

    fn input(&self) -> Vec<u8> {
        let mut nonce = [0; 32];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        [&TOKEN_TYPE[..], &nonce, &challenge_digest(), &self.key_id].concat()
    }
}

/// SHA-256 of the TokenChallenge (RFC 9577 §2.1): token type 2, the issuer
/// name, no redemption context and no origin, so a token is fetched before
/// the route that spends it is known.
fn challenge_digest() -> [u8; 32] {
    let name = ISSUER_NAME.as_bytes();
    let length = u16::try_from(name.len()).unwrap_or(u16::MAX).to_be_bytes();
    Sha256::new()
        .chain_update(TOKEN_TYPE)
        .chain_update(length)
        .chain_update(name)
        .chain_update([0])
        .chain_update([0, 0])
        .finalize()
        .into()
}

/// One unredeemed token: what a fast relay takes. Hex on the wire, where a
/// Mosh+ side gives its peer tokens for a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FastToken(Vec<u8>);

impl FastToken {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        (bytes.len() == TOKEN_SIZE).then_some(Self(bytes))
    }

    /// The key id of the issuer that signed it.
    pub fn key_id(&self) -> [u8; 32] {
        let mut id = [0; 32];
        id.copy_from_slice(&self.0[INPUT_SIZE - 32..INPUT_SIZE]);
        id
    }
}

impl TryFrom<String> for FastToken {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        hex::decode(text)
            .ok()
            .and_then(Self::from_bytes)
            .ok_or_else(|| "not a fast token".into())
    }
}

impl From<FastToken> for String {
    fn from(token: FastToken) -> Self {
        hex::encode(token.0)
    }
}

/// A batch in flight: the token inputs and blinding secrets the device keeps
/// until the issuer answers. Kept before the request goes out, so a crash
/// cannot lose a batch the issuer already counted.
#[derive(Clone, Serialize, Deserialize)]
pub struct TokenBatch {
    key_id: String,
    pending: Vec<PendingToken>,
}

#[derive(Clone, Serialize, Deserialize)]
struct PendingToken {
    input: String,
    blinded: String,
    secret: String,
}

impl TokenBatch {
    pub fn prepare(issuer: &FastTokenIssuer, count: usize) -> Result<Self, String> {
        if count == 0 || count > MAX_BATCH {
            return Err("invalid fast token batch size".into());
        }
        let pending = (0..count)
            .map(|_| {
                let input = issuer.input();
                let blinded = issuer
                    .key
                    .blind(&mut DefaultRng, &input)
                    .map_err(|_| "fast token blinding failed")?;
                Ok(PendingToken {
                    input: hex::encode(&input),
                    blinded: hex::encode(&blinded.blind_message.0),
                    secret: hex::encode(&blinded.secret.0),
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            key_id: hex::encode(issuer.key_id),
            pending,
        })
    }

    /// The TokenRequests to send, in batch order.
    pub fn requests(&self) -> Vec<Vec<u8>> {
        let id = hex::decode(&self.key_id).unwrap_or_default();
        self.pending
            .iter()
            .map(|p| {
                let blinded = hex::decode(&p.blinded).unwrap_or_default();
                [
                    &TOKEN_TYPE[..],
                    &[id.last().copied().unwrap_or(0)],
                    &blinded,
                ]
                .concat()
            })
            .collect()
    }

    /// Unblinds the issuer's answers, one per request in order. Every token
    /// must verify under the pinned key, so an issuer cannot mark one
    /// account's tokens with a key of their own.
    pub fn finalize(
        &self,
        issuer: &FastTokenIssuer,
        replies: Vec<BlindSignature>,
    ) -> Result<Vec<FastToken>, String> {
        if replies.len() != self.pending.len() || self.key_id != hex::encode(issuer.key_id) {
            return Err("fast token answer does not match the batch".into());
        }
        self.pending
            .iter()
            .zip(replies)
            .map(|(pending, reply)| pending.finalize(issuer, &reply))
            .collect()
    }
}

impl PendingToken {
    fn finalize(
        &self,
        issuer: &FastTokenIssuer,
        reply: &BlindSignature,
    ) -> Result<FastToken, String> {
        let decode = |text: &str| hex::decode(text).map_err(|_| "invalid saved fast token batch");
        let input = decode(&self.input)?;
        let state = BlindingResult {
            blind_message: BlindMessage(decode(&self.blinded)?),
            secret: Secret(decode(&self.secret)?),
            msg_randomizer: None,
        };
        let signature = issuer
            .key
            .finalize(reply, &state, &input)
            .map_err(|_| "fast token answer is not the pinned issuer's")?;
        Ok(FastToken([input, signature.0].concat()))
    }
}
