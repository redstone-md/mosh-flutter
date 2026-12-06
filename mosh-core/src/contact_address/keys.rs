//! Everything an address derives from its 32-byte secret (ADR 0056): the
//! link-signing key, the sealing key pair, one host key per installation
//! (the identity key of that installation's onion service for the address,
//! so the link names every .onion), the request wake secret and the route.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::SigningKey;
use openmls_rust_crypto::RustCrypto;
use openmls_traits::crypto::OpenMlsCrypto;
use openmls_traits::types::{
    HashType, HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType,
};
use sha2::{Digest, Sha256};

/// The DM ciphersuite's HPKE: DHKEM-X25519, HKDF-SHA256, AES-128-GCM.
const HPKE: HpkeConfig = HpkeConfig(
    HpkeKemType::DhKem25519,
    HpkeKdfType::HkdfSha256,
    HpkeAeadType::AesGcm128,
);

/// The keys one address secret yields. Two devices holding the same secret
/// derive byte-identical keys, so they render byte-identical links.
pub(crate) struct AddressKeys {
    pub sign: SigningKey,
    /// What every installation's onion service key derives from, info
    /// `mosh-contact-host-v2`.
    host_root: [u8; 32],
    seal_private: Vec<u8>,
    pub seal_public: [u8; 32],
    /// The request wake secret, info `mosh-contact-wake-v1`.
    wake: [u8; 32],
}

/// mosh-wake hashes this label and a request wake secret's text into its
/// handle.
const WAKE_HANDLE_LABEL: &[u8] = b"mosh-wake-request-v1";

/// The request wake handle of the request wake secret `secret`, in its
/// base64url text, as mosh-wake derives it (ADR 0056, "Waking an owner
/// phone").
pub(crate) fn request_handle(secret: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(WAKE_HANDLE_LABEL)
        .chain_update(secret.as_bytes())
        .finalize()
        .into()
}

impl AddressKeys {
    pub fn derive(secret: &[u8; 32]) -> Self {
        let crypto = RustCrypto::default();
        let prk = crypto
            .hkdf_extract(HashType::Sha2_256, &[], secret)
            .expect("HKDF-SHA256 extract");
        let expand = |info: &[u8]| -> [u8; 32] {
            crypto
                .hkdf_expand(HashType::Sha2_256, prk.as_slice(), info, 32)
                .expect("HKDF-SHA256 expand")
                .as_slice()
                .try_into()
                .expect("32 expanded bytes")
        };
        let seal = crypto
            .derive_hpke_keypair(HPKE, &expand(b"mosh-contact-seal-v1"))
            .expect("X25519 key pair");
        Self {
            sign: SigningKey::from_bytes(&expand(b"mosh-contact-sign-v1")),
            host_root: expand(b"mosh-contact-host-v2"),
            seal_public: seal
                .public
                .as_slice()
                .try_into()
                .expect("X25519 public key"),
            seal_private: seal.private.to_vec(),
            wake: expand(b"mosh-contact-wake-v1"),
        }
    }

    pub fn address_public(&self) -> [u8; 32] {
        self.sign.verifying_key().to_bytes()
    }

    pub fn route(&self) -> Route {
        Route::of(&self.address_public())
    }

    /// The onion service key `installation` hosts the address under: its
    /// public half is that installation's .onion for the address. Each
    /// installation is its own service (ADR 0058), and a reset changes
    /// them all.
    pub fn host_of(&self, installation: &str) -> SigningKey {
        let key = RustCrypto::default()
            .hkdf_expand(
                HashType::Sha2_256,
                &self.host_root,
                installation.as_bytes(),
                32,
            )
            .expect("HKDF-SHA256 expand");
        SigningKey::from_bytes(key.as_slice().try_into().expect("32 expanded bytes"))
    }

    /// The secret the account's phones join the request wake handle with,
    /// as the wake service takes it: unpadded base64url.
    pub fn wake_secret(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.wake)
    }

    /// The request wake handle the link carries; it reveals not the secret.
    pub fn wake_handle(&self) -> [u8; 32] {
        request_handle(&self.wake_secret())
    }

    /// Opens a frame sealed to this address with [`seal`].
    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        open(&self.seal_private, &self.address_public(), sealed)
    }
}

/// The route (its onion service's name) and channels of one address key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Route {
    hex: String,
}

impl Route {
    pub fn of(address_public: &[u8; 32]) -> Self {
        Self {
            hex: hex_prefix(b"mosh-contact-route-v1", address_public),
        }
    }

    pub fn room(&self) -> String {
        format!("contact-{}", self.hex)
    }

    pub fn request_channel(&self) -> String {
        format!("contact-{}-req", self.hex)
    }

    /// The channel only this request's opener knows: its name travels only
    /// inside the sealed request, because a host's publish reaches every
    /// guest subscribed to the channel.
    pub fn reply_channel(&self, request_id: &[u8; 16]) -> String {
        format!(
            "contact-{}-reply-{}",
            self.hex,
            hex_prefix(b"mosh-contact-reply-v1", request_id)
        )
    }
}

/// Whether `channel` belongs to a contact address route, so the DM runtime
/// claims it from the inbox.
pub(crate) fn is_contact_channel(channel: &str) -> bool {
    channel.starts_with("contact-")
}

fn hex_prefix(label: &[u8], value: &[u8]) -> String {
    let digest = Sha256::new()
        .chain_update(label)
        .chain_update(value)
        .finalize();
    hex::encode(&digest[..16])
}

/// A one-time X25519 key pair, used by an opener for the replies to one
/// request.
pub(crate) fn reply_key_pair(ikm: &[u8; 32]) -> (Vec<u8>, [u8; 32]) {
    let pair = RustCrypto::default()
        .derive_hpke_keypair(HPKE, ikm)
        .expect("X25519 key pair");
    let public = pair
        .public
        .as_slice()
        .try_into()
        .expect("X25519 public key");
    (pair.private.to_vec(), public)
}

/// HPKE-seals `plaintext` to `public`, bound to `info`.
pub(crate) fn seal(public: &[u8; 32], info: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let sealed = RustCrypto::default()
        .hpke_seal(HPKE, public, info, &[], plaintext)
        .map_err(|error| format!("{error:?}"))?;
    let kem = sealed.kem_output.as_slice();
    let mut out = Vec::with_capacity(32 + sealed.ciphertext.as_slice().len());
    out.extend_from_slice(kem);
    out.extend_from_slice(sealed.ciphertext.as_slice());
    Ok(out)
}

/// The inverse of [`seal`] for the holder of `private`.
pub(crate) fn open(private: &[u8], info: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 32 {
        return Err("sealed frame too short".into());
    }
    let (kem, ciphertext) = sealed.split_at(32);
    let input = HpkeCiphertext {
        kem_output: kem.to_vec().into(),
        ciphertext: ciphertext.to_vec().into(),
    };
    RustCrypto::default()
        .hpke_open(HPKE, &input, private, info, &[])
        .map_err(|error| format!("{error:?}"))
}
