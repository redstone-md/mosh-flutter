use super::{
    invalid,
    types::{DeviceMessage, Result},
    MAX_PACKET_BYTES,
};
use crate::device_link::{
    identity::DeviceIdentity,
    roster::{public_key, DeviceRoster},
    types::DeviceDescriptor,
};
use crate::onion_address::OnionAddress;
use ed25519_dalek::{Signature, Signer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const CLAIM_CONTEXT: &[u8] = b"mosh-dm-client-v1\0";
const PACKET_CONTEXT: &[u8] = b"mosh-dm-admission-v1\0";
const MAX_DISPLAY_NAME_BYTES: usize = 256;

#[cfg(test)]
thread_local! {
    static CLAIM_SIGNATURES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn claim_signature_count() -> usize {
    CLAIM_SIGNATURES.get()
}

/// One locally generated signature, never a cached authorization decision.
#[derive(Default)]
pub(in crate::private_dm_runtime) struct LocalClaimSigner {
    signed: Option<([u8; 32], String)>,
    onion: Option<OnionAddress>,
}

impl LocalClaimSigner {
    /// The onion this installation answers at, named in every later claim.
    pub(super) fn answer_at(&mut self, onion: Option<OnionAddress>) {
        self.onion = onion;
    }

    pub(super) fn claim(
        &mut self,
        identity: &DeviceIdentity,
        roster: &DeviceRoster,
        session: &str,
        signer: &[u8],
        name: &str,
    ) -> Result<IdentityClaim> {
        let mut claim = IdentityClaim::unsigned(identity, roster, session, signer, name)?;
        claim.onion = self.onion;
        let bytes = claim.bytes()?;
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        claim.signature = match &self.signed {
            Some((previous, signature)) if *previous == digest => signature.clone(),
            _ => {
                let signature = sign_claim(identity, &bytes);
                self.signed = Some((digest, signature.clone()));
                signature
            }
        };
        Ok(claim)
    }
}

fn sign_claim(identity: &DeviceIdentity, bytes: &[u8]) -> String {
    #[cfg(test)]
    CLAIM_SIGNATURES.set(CLAIM_SIGNATURES.get() + 1);
    hex::encode(identity.key().sign(bytes).to_bytes())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct IdentityClaim {
    pub session_id: String,
    pub roster: DeviceRoster,
    pub device_id: String,
    pub mls_signer: String,
    pub display_name: String,
    /// Where this device answers over Tor, so an anonymous chat reaches
    /// every device of both users (MOSH-178).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onion: Option<OnionAddress>,
    signature: String,
}

impl IdentityClaim {
    /// A claim without an onion, as builds before MOSH-178 signed it.
    #[cfg(test)]
    pub fn create(
        identity: &DeviceIdentity,
        session: &str,
        signer: &[u8],
        name: &str,
    ) -> Result<Self> {
        Self::create_with_roster(identity, identity.roster(), session, signer, name)
    }

    #[cfg(test)]
    pub fn create_with_roster(
        identity: &DeviceIdentity,
        roster: &DeviceRoster,
        session: &str,
        signer: &[u8],
        name: &str,
    ) -> Result<Self> {
        Self::create_answering_at(identity, roster, session, signer, name, None)
    }

    /// A claim that names the onion this device answers at.
    pub fn create_answering_at(
        identity: &DeviceIdentity,
        roster: &DeviceRoster,
        session: &str,
        signer: &[u8],
        name: &str,
        onion: Option<OnionAddress>,
    ) -> Result<Self> {
        let mut claim = Self::unsigned(identity, roster, session, signer, name)?;
        claim.onion = onion;
        claim.signature = sign_claim(identity, &claim.bytes()?);
        Ok(claim)
    }

    fn unsigned(
        identity: &DeviceIdentity,
        roster: &DeviceRoster,
        session: &str,
        signer: &[u8],
        name: &str,
    ) -> Result<Self> {
        if !(roster.extends(identity.roster()).map_err(|_| invalid())?
            || identity.roster().extends(roster).map_err(|_| invalid())?)
            || !identity
                .roster()
                .devices()
                .map_err(|_| invalid())?
                .contains(identity.device())
            || !roster
                .devices()
                .map_err(|_| invalid())?
                .contains(identity.device())
        {
            return Err(invalid());
        }
        Ok(Self {
            session_id: session.into(),
            roster: roster.clone(),
            device_id: identity.device().device_id.clone(),
            mls_signer: hex::encode(signer),
            display_name: name.into(),
            onion: None,
            signature: String::new(),
        })
    }

    /// A claim without an onion signs the fields it always had, so claims
    /// stored before onions keep verifying.
    fn bytes(&self) -> Result<Vec<u8>> {
        let fields = (
            &self.session_id,
            &self.roster,
            &self.device_id,
            &self.mls_signer,
            &self.display_name,
        );
        let json = match &self.onion {
            None => serde_json::to_vec(&fields),
            Some(onion) => serde_json::to_vec(&(fields, onion.to_string())),
        };
        let mut bytes = CLAIM_CONTEXT.to_vec();
        bytes.extend(json.map_err(|_| invalid())?);
        Ok(bytes)
    }

    pub fn device(&self) -> Result<DeviceDescriptor> {
        self.roster
            .devices()
            .map_err(|_| invalid())?
            .into_iter()
            .find(|device| device.device_id == self.device_id)
            .ok_or_else(invalid)
    }

    pub fn verify(&self, session: &str) -> Result<()> {
        if self.session_id != session
            || self.display_name.is_empty()
            || self.display_name.len() > MAX_DISPLAY_NAME_BYTES
        {
            return Err(invalid());
        }
        public_key(&self.mls_signer).map_err(|_| invalid())?;
        verify(
            &self.device()?.signing_public_key,
            &self.signature,
            &self.bytes()?,
        )
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct DevicePacket {
    pub roster: DeviceRoster,
    pub sender: String,
    pub recipient: String,
    pub message: DeviceMessage,
    signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history_metadata: Option<super::history_metadata::HistoryMetadata>,
}

impl DevicePacket {
    pub fn fits_stream(identity: &DeviceIdentity, peer: &str, message: DeviceMessage) -> bool {
        Self::seal(identity, peer, message)
            .ok()
            .and_then(|packet| {
                crate::stream_transport::frame_for_channel(super::DEVICE_CHANNEL, &packet)
            })
            .is_some_and(|frame| frame.len() <= 64 * 1024)
    }

    pub fn seal(
        identity: &DeviceIdentity,
        recipient: &str,
        mut message: DeviceMessage,
    ) -> Result<Vec<u8>> {
        let metadata = super::history_metadata::HistoryMetadata::detach(&mut message);
        let mut packet = Self {
            roster: identity.roster().clone(),
            sender: identity.device().device_id.clone(),
            recipient: recipient.into(),
            message,
            signature: String::new(),
            history_metadata: None,
        };
        packet.signature = hex::encode(identity.key().sign(&packet.bytes()?).to_bytes());
        if let Some(mut metadata) = metadata {
            metadata.sign(identity, &packet.signature)?;
            packet.history_metadata = Some(metadata);
        }
        let bytes = serde_json::to_vec(&packet).map_err(|_| invalid())?;
        if bytes.len() > MAX_PACKET_BYTES {
            return Err(invalid());
        }
        Ok(bytes)
    }

    pub fn open(bytes: &[u8], recipient: &str) -> Result<Self> {
        if bytes.len() > MAX_PACKET_BYTES {
            return Err(invalid());
        }
        let mut packet: Self = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if packet.recipient != recipient {
            return Err(invalid());
        }
        verify(
            &packet.device()?.signing_public_key,
            &packet.signature,
            &packet.bytes()?,
        )?;
        if let Some(metadata) = packet.history_metadata.take() {
            let key = packet.device()?.signing_public_key;
            metadata.restore(&mut packet.message, &key, &packet.signature)?;
        }
        Ok(packet)
    }

    pub fn device(&self) -> Result<DeviceDescriptor> {
        self.roster
            .devices()
            .map_err(|_| invalid())?
            .into_iter()
            .find(|device| device.device_id == self.sender)
            .ok_or_else(invalid)
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = PACKET_CONTEXT.to_vec();
        bytes.extend(
            serde_json::to_vec(&(&self.roster, &self.sender, &self.recipient, &self.message))
                .map_err(|_| invalid())?,
        );
        Ok(bytes)
    }
}

pub(super) fn verify(key: &str, signature: &str, bytes: &[u8]) -> Result<()> {
    let signature = hex::decode(signature).map_err(|_| invalid())?;
    let signature = Signature::from_slice(&signature).map_err(|_| invalid())?;
    let key = public_key(key).map_err(|_| invalid())?;
    crate::signature_verification::verify_key(&key, &signature, bytes).map_err(|_| invalid())
}
