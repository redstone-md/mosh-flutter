//! The device's fast-relay tokens (MOSH-180): the batch in flight and the
//! tokens not yet spent, kept in the encrypted store.
//!
//! A refill is prepared here, sent by the app to the token issuer through
//! Tor, and completed here: the request proves a current Mosh+ certificate
//! and that this device belongs to its account; the tokens it returns name
//! neither.
use super::fast_tokens::{FastToken, FastTokenIssuer, TokenBatch, MAX_BATCH};
use super::{Certificate, PlusRuntime};
use crate::device_link::{account_certificate::AccountCertificate, identity::DeviceIdentity};
use base64::{engine::general_purpose::STANDARD, Engine};
use blind_rsa_signatures::BlindSignature;
use ed25519_dalek::Signer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const RECORD: &str = "fast-tokens-v1";
/// The signature over a refill request names what it is for.
pub(super) const REQUEST_LABEL: &[u8] = b"mosh-fast-tokens-v1\0";

#[derive(Default, Serialize, Deserialize)]
struct Wallet {
    key_id: String,
    batch: Option<TokenBatch>,
    tokens: Vec<String>,
}

/// What the app posts to the token issuer.
#[derive(Serialize)]
struct RefillRequest<'a> {
    certificate: &'a Certificate,
    delegation: AccountCertificate,
    signature: String,
    requests: Vec<String>,
}

#[derive(Deserialize)]
struct RefillResponse {
    responses: Vec<String>,
}

impl PlusRuntime {
    /// The refill request for `count` tokens, as JSON for the issuer,
    /// signed by this installation (`local_account`). A batch the issuer may
    /// already have signed is asked for again rather than replaced. Needs a
    /// Mosh+ certificate current at `now`.
    pub fn prepare_fast_tokens(
        &mut self,
        issuer_key: &str,
        count: usize,
        local_account: &str,
        now: u64,
    ) -> Result<String, String> {
        let issuer = FastTokenIssuer::new(issuer_key)?;
        let certificate = self.current_certificate(now).ok_or("Mosh+ is not active")?;
        let mut wallet = self.wallet_for(&issuer)?;
        let batch = match wallet.batch.clone() {
            Some(batch) => batch,
            None => TokenBatch::prepare(&issuer, count.min(MAX_BATCH))?,
        };
        wallet.batch = Some(batch.clone());
        self.save_wallet(&wallet)?;
        let requests = batch.requests();
        let (delegation, signature) =
            self.prove_device(local_account, &request_digest(&requests))?;
        serde_json::to_string(&RefillRequest {
            certificate: &certificate,
            delegation,
            signature,
            requests: requests.iter().map(|r| STANDARD.encode(r)).collect(),
        })
        .map_err(|_| "fast token request encoding failed".into())
    }

    /// Unblinds the issuer's answer to the batch in flight and keeps its
    /// tokens. Answers how many tokens the device holds now.
    pub fn complete_fast_tokens(
        &mut self,
        issuer_key: &str,
        response_json: &str,
    ) -> Result<usize, String> {
        let issuer = FastTokenIssuer::new(issuer_key)?;
        let mut wallet = self.wallet_for(&issuer)?;
        let batch = wallet
            .batch
            .take()
            .ok_or("no fast token request in flight")?;
        let response: RefillResponse =
            serde_json::from_str(response_json).map_err(|_| "invalid fast token answer")?;
        let replies = response
            .responses
            .iter()
            .map(|r| STANDARD.decode(r).map(BlindSignature))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid fast token answer")?;
        let tokens = batch.finalize(&issuer, replies)?;
        wallet
            .tokens
            .extend(tokens.iter().map(|t| hex::encode(t.as_bytes())));
        self.save_wallet(&wallet)?;
        Ok(wallet.tokens.len())
    }

    /// How many unspent tokens the device holds.
    pub fn fast_token_stock(&self) -> usize {
        self.load_wallet().map_or(0, |wallet| wallet.tokens.len())
    }

    /// Takes `count` tokens for one route, or none when fewer are left. They
    /// leave the store before they are handed out, so none is spent twice.
    pub fn take_fast_tokens(&mut self, count: usize) -> Option<Vec<FastToken>> {
        let mut wallet = self.load_wallet().ok()?;
        if count == 0 || wallet.tokens.len() < count {
            return None;
        }
        let taken: Vec<String> = wallet.tokens.drain(..count).collect();
        self.save_wallet(&wallet).ok()?;
        taken
            .into_iter()
            .map(|t| hex::decode(t).ok().and_then(FastToken::from_bytes))
            .collect()
    }

    /// The issuer key id of the tokens held, when at least `count` are.
    pub fn fast_token_issuer(&self, count: usize) -> Option<[u8; 32]> {
        let wallet = self.load_wallet().ok()?;
        let key_id = hex::decode(&wallet.key_id).ok()?.try_into().ok()?;
        (count > 0 && wallet.tokens.len() >= count).then_some(key_id)
    }

    /// Puts back tokens taken for a route that never sent them, first in
    /// line again.
    pub fn restore_fast_tokens(&mut self, tokens: &[FastToken]) -> Result<(), String> {
        let mut wallet = self.load_wallet()?;
        let restored = tokens.iter().map(|t| hex::encode(t.as_bytes()));
        wallet.tokens.splice(..0, restored);
        self.save_wallet(&wallet)
    }

    /// A held certificate whose paid period covers `now`; a renewal that
    /// starts later does not count yet.
    fn current_certificate(&self, now: u64) -> Option<Certificate> {
        let account = &self.state.account_id;
        let held = self.state.certificate.iter();
        held.chain(self.state.mainnet.certificates.values())
            .filter(|c| c.mainnet.as_ref().is_none_or(|m| m.valid_from_ms <= now))
            .find(|c| self.issuer.verify(c, account, now).is_ok())
            .cloned()
    }

    /// This device's delegation from the account and its signature over
    /// `digest`.
    fn prove_device(
        &self,
        local_account: &str,
        digest: &[u8; 32],
    ) -> Result<(AccountCertificate, String), String> {
        let identity =
            DeviceIdentity::open(self.store.clone(), local_account).map_err(|e| e.to_string())?;
        let delegation = identity
            .account_certificate()
            .map_err(|e| e.to_string())?
            .filter(|c| c.root == self.state.account_id)
            .ok_or("this device holds no delegation from the Mosh+ account")?;
        let signed = [REQUEST_LABEL, digest].concat();
        Ok((
            delegation,
            hex::encode(identity.key().sign(&signed).to_bytes()),
        ))
    }

    /// The wallet for `issuer`: tokens of another key are of no use.
    fn wallet_for(&self, issuer: &FastTokenIssuer) -> Result<Wallet, String> {
        let key_id = hex::encode(issuer.key_id());
        Ok(match self.load_wallet()? {
            wallet if wallet.key_id == key_id => wallet,
            _ => Wallet {
                key_id,
                ..Wallet::default()
            },
        })
    }

    fn load_wallet(&self) -> Result<Wallet, String> {
        let saved = self
            .store
            .get_plus_record(RECORD)
            .map_err(|e| e.to_string())?;
        saved.map_or(Ok(Wallet::default()), |bytes| {
            serde_json::from_slice(&bytes).map_err(|_| "invalid saved fast tokens".into())
        })
    }

    fn save_wallet(&self, wallet: &Wallet) -> Result<(), String> {
        let bytes = serde_json::to_vec(wallet).map_err(|_| "fast token encoding failed")?;
        self.store
            .put_plus_record(RECORD, &bytes)
            .map_err(|e| e.to_string())
    }
}

/// SHA-256 over a batch's TokenRequests in order: what the device signs.
fn request_digest(requests: &[Vec<u8>]) -> [u8; 32] {
    requests
        .iter()
        .fold(Sha256::new(), |hash, request| hash.chain_update(request))
        .finalize()
        .into()
}
