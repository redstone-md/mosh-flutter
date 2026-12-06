use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

use super::types::{DeviceDescriptor, DeviceLinkError, DeviceLinkErrorKind, Result};

const ROSTER_CONTEXT: &[u8] = b"mosh-device-roster-v1\0";
const REMOVAL_CONTEXT: &[u8] = b"mosh-device-roster-remove-v2\0";
const DEVICE_CONTEXT: &[u8] = b"mosh-device-id-v1\0";
const ROSTER_VERSION: u32 = 1;
const REMOVAL_VERSION: u32 = 2;
pub(crate) const DEFAULT_DEVICE_NAME: &str = "Desktop";
pub(crate) const MAX_NAME_CHARS: usize = 64;

#[cfg(test)]
thread_local! {
    static DIGEST_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod prefix_tests;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Authorization {
    version: u32,
    parent: Option<String>,
    signer: String,
    device: DeviceDescriptor,
    signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRoster {
    entries: Vec<Authorization>,
    // Each immutable chain verifies once. Wire/storage decoding starts cold.
    #[serde(skip)]
    verified: OnceLock<Result<Vec<DeviceDescriptor>>>,
}

pub(crate) fn invalid() -> DeviceLinkError {
    DeviceLinkError::new(DeviceLinkErrorKind::InvalidRoster)
}

pub(crate) fn public_key(hex_key: &str) -> Result<VerifyingKey> {
    let bytes: [u8; 32] = hex::decode(hex_key)
        .map_err(|_| invalid())?
        .try_into()
        .map_err(|_| invalid())?;
    let key = VerifyingKey::from_bytes(&bytes).map_err(|_| invalid())?;
    if key.is_weak() || hex::encode(bytes) != hex_key {
        return Err(invalid());
    }
    Ok(key)
}

pub(crate) fn device_id(key: &VerifyingKey) -> String {
    let mut hash = Sha256::new();
    hash.update(DEVICE_CONTEXT);
    hash.update(key.as_bytes());
    hex::encode(hash.finalize())
}

impl DeviceDescriptor {
    pub(crate) fn new(key: &SigningKey, account: &str) -> Self {
        Self {
            device_id: device_id(&key.verifying_key()),
            signing_public_key: hex::encode(key.verifying_key().as_bytes()),
            account_id: account.into(),
            name: DEFAULT_DEVICE_NAME.into(),
        }
    }

    /// The account this device speaks as. Its node is the transport's
    /// business (ADR 0057).
    pub fn account(&self) -> crate::account_id::AccountId {
        crate::account_id::AccountId::new(self.account_id.as_str())
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let key = public_key(&self.signing_public_key)?;
        if self.device_id != device_id(&key)
            || self.name.is_empty()
            || self.name.chars().count() > MAX_NAME_CHARS
            || self.name.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        public_key(&self.account_id)?;
        Ok(())
    }
}

impl Authorization {
    fn bytes(&self) -> Result<Vec<u8>> {
        let content = (&self.version, &self.parent, &self.signer, &self.device);
        let mut bytes = match self.version {
            ROSTER_VERSION => ROSTER_CONTEXT,
            REMOVAL_VERSION => REMOVAL_CONTEXT,
            _ => return Err(invalid()),
        }
        .to_vec();
        bytes.extend(serde_json::to_vec(&content).map_err(|_| invalid())?);
        Ok(bytes)
    }

    fn signed(
        version: u32,
        parent: Option<String>,
        signer: String,
        device: DeviceDescriptor,
        key: &SigningKey,
    ) -> Result<Self> {
        let mut entry = Self {
            version,
            parent,
            signer,
            device,
            signature: String::new(),
        };
        entry.signature = hex::encode(key.sign(&entry.bytes()?).to_bytes());
        Ok(entry)
    }
}

// Size exception (AGENTS.md): reads and writes of the signed chain share its private entries.
impl DeviceRoster {
    fn from_entries(entries: Vec<Authorization>) -> Self {
        Self {
            entries,
            verified: OnceLock::new(),
        }
    }

    pub(crate) fn extends(&self, base: &Self) -> Result<bool> {
        self.devices()?;
        Ok(self.entries.starts_with(&base.entries))
    }

    pub(crate) fn genesis(device: DeviceDescriptor, key: &SigningKey) -> Result<Self> {
        let entry =
            Authorization::signed(ROSTER_VERSION, None, device.device_id.clone(), device, key)?;
        let roster = Self::from_entries(vec![entry]);
        roster.devices()?;
        Ok(roster)
    }

    pub fn user_id(&self) -> String {
        self.entries
            .first()
            .map(|e| e.device.signing_public_key.clone())
            .unwrap_or_default()
    }

    pub fn digest(&self) -> Result<String> {
        #[cfg(test)]
        DIGEST_CALLS.set(DIGEST_CALLS.get() + 1);
        let mut hash = Sha256::new();
        hash.update(ROSTER_CONTEXT);
        hash.update(serde_json::to_vec(self).map_err(|_| invalid())?);
        Ok(hex::encode(hash.finalize()))
    }

    pub fn devices(&self) -> Result<Vec<DeviceDescriptor>> {
        self.verified.get_or_init(|| self.verify_devices()).clone()
    }

    fn verify_devices(&self) -> Result<Vec<DeviceDescriptor>> {
        if self.entries.is_empty() {
            return Err(invalid());
        }
        let mut devices: Vec<DeviceDescriptor> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            entry.device.validate()?;
            let key = self.authority(index, entry, &devices)?;
            let signature = hex::decode(&entry.signature).map_err(|_| invalid())?;
            let signature = Signature::from_slice(&signature).map_err(|_| invalid())?;
            crate::signature_verification::verify_key(&key, &signature, &entry.bytes()?)
                .map_err(|_| invalid())?;
            if entry.version == REMOVAL_VERSION {
                if entry.signer == entry.device.device_id || !devices.contains(&entry.device) {
                    return Err(invalid());
                }
                devices.retain(|d| d.device_id != entry.device.device_id);
            } else if devices.iter().any(|d| {
                d.device_id == entry.device.device_id || d.account_id == entry.device.account_id
            }) {
                return Err(invalid());
            } else {
                devices.push(entry.device.clone());
            }
        }
        Ok(devices)
    }

    pub(crate) fn known_device(&self, id: &str) -> Result<Option<DeviceDescriptor>> {
        self.devices()?;
        Ok(self
            .entries
            .iter()
            .rev()
            .find(|e| e.device.device_id == id)
            .map(|e| e.device.clone()))
    }

    pub(crate) fn removal_targets(&self) -> Result<Vec<DeviceDescriptor>> {
        self.devices()?;
        let mut removed: Vec<DeviceDescriptor> = Vec::new();
        for entry in self
            .entries
            .iter()
            .rev()
            .filter(|e| e.version == REMOVAL_VERSION)
        {
            if !removed
                .iter()
                .any(|d| d.device_id == entry.device.device_id)
            {
                removed.push(entry.device.clone());
            }
        }
        Ok(removed)
    }

    fn authority(
        &self,
        index: usize,
        entry: &Authorization,
        devices: &[DeviceDescriptor],
    ) -> Result<VerifyingKey> {
        if !matches!(entry.version, ROSTER_VERSION | REMOVAL_VERSION) {
            return Err(invalid());
        }
        if index == 0 {
            if entry.version != ROSTER_VERSION
                || entry.parent.is_some()
                || entry.signer != entry.device.device_id
            {
                return Err(invalid());
            }
            return public_key(&entry.device.signing_public_key);
        }
        let parent = Self::from_entries(self.entries[..index].to_vec());
        if entry.parent.as_ref() != Some(&parent.digest()?) {
            return Err(invalid());
        }
        let signer = devices
            .iter()
            .find(|d| d.device_id == entry.signer)
            .ok_or_else(invalid)?;
        public_key(&signer.signing_public_key)
    }

    pub(crate) fn extend(&self, device: DeviceDescriptor, key: &SigningKey) -> Result<Self> {
        let signer = device_id(&key.verifying_key());
        self.with_entry(Authorization::signed(
            ROSTER_VERSION,
            Some(self.digest()?),
            signer,
            device,
            key,
        )?)
    }

    pub(crate) fn revoke(&self, target: &str, key: &SigningKey) -> Result<Self> {
        let device = self
            .devices()?
            .into_iter()
            .find(|d| d.device_id == target)
            .ok_or_else(invalid)?;
        self.with_entry(Authorization::signed(
            REMOVAL_VERSION,
            Some(self.digest()?),
            device_id(&key.verifying_key()),
            device,
            key,
        )?)
    }

    fn with_entry(&self, entry: Authorization) -> Result<Self> {
        let mut entries = self.entries.clone();
        entries.push(entry);
        let next = Self::from_entries(entries);
        next.devices()?;
        Ok(next)
    }

    /// The last entry that added or removed `device_id`: a device revoked
    /// and linked again stands at a later one.
    pub(crate) fn link_of(&self, device_id: &str) -> Result<Option<usize>> {
        self.devices()?;
        Ok((self.entries.iter()).rposition(|e| e.device.device_id == device_id))
    }

    pub(crate) fn removal_author(&self, target: &str) -> Result<Option<String>> {
        self.devices()?;
        Ok(self
            .entries
            .iter()
            .rev()
            .find(|e| e.device.device_id == target && e.version == REMOVAL_VERSION)
            .map(|e| e.signer.clone()))
    }

    /// A fresh addition grants roster access, but cannot renew an MLS leaf
    /// admitted before an intervening removal.
    pub(crate) fn revoked_since(&self, admission: &Self, target: &str) -> Result<bool> {
        if !self.extends(admission)? {
            return Err(invalid());
        }
        Ok(self.entries[admission.entries.len()..]
            .iter()
            .any(|e| e.version == REMOVAL_VERSION && e.device.device_id == target))
    }

    pub(crate) fn authorizes_admitted(
        &self,
        admission: &Self,
        device: &DeviceDescriptor,
    ) -> Result<bool> {
        Ok(!self.revoked_since(admission, &device.device_id)? && self.devices()?.contains(device))
    }

    pub(crate) fn has_removal_since(&self, base: &Self) -> Result<bool> {
        if !self.extends(base)? {
            return Err(invalid());
        }
        Ok(self.entries[base.entries.len()..]
            .iter()
            .any(|e| e.version == REMOVAL_VERSION))
    }

    pub(crate) fn first_removal_since(
        &self,
        admission: &Self,
        target: &str,
    ) -> Result<Option<Self>> {
        if !self.extends(admission)? {
            return Err(invalid());
        }
        Ok(self.entries[admission.entries.len()..]
            .iter()
            .position(|e| e.device.device_id == target && e.version == REMOVAL_VERSION)
            .map(|index| {
                Self::from_entries(self.entries[..=admission.entries.len() + index].to_vec())
            }))
    }

    pub(crate) fn verifies_removal(&self, base: &Self, target: &str, signer: &str) -> Result<()> {
        self.verifies_removal_extension(base, target, signer)?;
        let last = self.entries.last().ok_or_else(invalid)?;
        if !base.devices()?.contains(&last.device) {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn verifies_removal_extension(
        &self,
        base: &Self,
        target: &str,
        signer: &str,
    ) -> Result<()> {
        let last = self.entries.last().ok_or_else(invalid)?;
        if !self.extends(base)?
            || last.version != REMOVAL_VERSION
            || last.device.device_id != target
            || last.signer != signer
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn verifies_addition(
        &self,
        base: &Self,
        device: &DeviceDescriptor,
        signer: &str,
    ) -> Result<()> {
        self.devices()?;
        let Some(last) = self.entries.last() else {
            return Err(invalid());
        };
        let parent = Self::from_entries(self.entries[..self.entries.len() - 1].to_vec());
        if last.version != ROSTER_VERSION
            || parent.digest()? != base.digest()?
            || &last.device != device
            || last.signer != signer
        {
            return Err(invalid());
        }
        Ok(())
    }
}
