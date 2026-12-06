//! The onion service keys in arti's keystore, read and written without
//! the Tor network (MOSH-177).
//!
//! The installation's own DM service key is made by arti on first use and
//! kept for good, so its .onion can go into an invitation while Tor is not
//! running. A contact address's key derives from the address secret, so
//! every device of the account hosts the same .onion and a reset moves it;
//! the old generation's keys and service state are deleted when it retires.

use arti_client::config::onion_service::OnionServiceConfigBuilder;
use arti_client::config::{TorClientConfig, TorClientConfigBuilder};
use arti_client::TorClient;
use tor_hscrypto::pk::HsIdKeypair;
use tor_hsservice::{HsIdKeypairSpecifier, HsIdPublicKeySpecifier, HsNickname};
use tor_keymgr::{ArtiNativeKeystore, KeyMgr, KeyMgrBuilder, KeystoreSelector};
use tor_llcrypto::pk::ed25519::{ExpandedKeypair, Keypair};

use super::TorDirs;
use crate::onion_address::OnionAddress;

/// The DM service's name in the keystore. Never rotated: chats pin it.
pub(super) const DM_SERVICE: &str = "mosh-dm";

pub(super) struct Keys {
    config: TorClientConfig,
    store: KeyMgr,
    dirs: TorDirs,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(super) fn nickname(name: &str) -> Result<HsNickname, String> {
    name.parse().map_err(text)
}

impl Keys {
    /// The keystore arti itself uses: `<state>/keystore`, with arti's
    /// permission rules.
    pub(super) fn open(dirs: &TorDirs) -> Result<Self, String> {
        let config = TorClientConfigBuilder::from_directories(&dirs.state, &dirs.cache)
            .build()
            .map_err(text)?;
        let keystore = ArtiNativeKeystore::from_path_and_mistrust(
            dirs.state.join("keystore"),
            config.fs_mistrust(),
        )
        .map_err(text)?;
        let store = KeyMgrBuilder::default()
            .primary_store(Box::new(keystore))
            .build()
            .map_err(text)?;
        Ok(Self {
            config,
            store,
            dirs: dirs.clone(),
        })
    }

    pub(super) fn config(&self) -> &TorClientConfig {
        &self.config
    }

    /// This installation's DM onion, created on first use.
    pub(super) fn dm_onion(&self) -> Result<OnionAddress, String> {
        self.onion_or_new(&nickname(DM_SERVICE)?)
    }

    /// The .onion of the service `name`, whose key is created here unless
    /// it exists, as arti does when it launches the service.
    pub(super) fn onion_or_new(&self, name: &HsNickname) -> Result<OnionAddress, String> {
        let service = OnionServiceConfigBuilder::default()
            .nickname(name.clone())
            .build()
            .map_err(text)?;
        let service = TorClient::<tor_rtcompat::tokio::TokioRustlsRuntime>::create_onion_service(
            &self.config,
            service,
        )
        .map_err(text)?;
        service
            .generate_identity_key(KeystoreSelector::Primary)
            .map(OnionAddress::from)
            .map_err(text)
    }

    /// Puts the key derived from `seed` under `name`, unless it is there,
    /// and gives its .onion: the Ed25519 public key of `seed`.
    pub(super) fn install(
        &self,
        name: &HsNickname,
        seed: &[u8; 32],
    ) -> Result<OnionAddress, String> {
        let pair = ExpandedKeypair::from(&Keypair::from_bytes(seed));
        let onion = OnionAddress::from_bytes(pair.public().to_bytes());
        if self.onion_of(name)? != Some(onion) {
            self.store
                .insert(
                    HsIdKeypair::from(pair),
                    &HsIdKeypairSpecifier::new(name.clone()),
                    KeystoreSelector::Primary,
                    true,
                )
                .map_err(text)?;
        }
        Ok(onion)
    }

    /// The .onion whose key is kept under `name`, if any.
    pub(super) fn onion_of(&self, name: &HsNickname) -> Result<Option<OnionAddress>, String> {
        self.store
            .get::<tor_hscrypto::pk::HsIdKey>(&HsIdPublicKeySpecifier::new(name.clone()))
            .map(|key| key.map(|key| OnionAddress::from(key.id())))
            .map_err(text)
    }

    /// Forgets the service `name` for good: every key arti keeps for it and
    /// its saved state. The service must be stopped first.
    pub(super) fn remove(&self, name: &HsNickname) -> Result<(), String> {
        self.store
            .remove::<HsIdKeypair>(
                &HsIdKeypairSpecifier::new(name.clone()),
                KeystoreSelector::Primary,
            )
            .map_err(text)?;
        let name = name.to_string();
        for dir in [
            self.dirs.state.join("keystore").join("hss").join(&name),
            self.dirs.state.join("hss").join(&name),
        ] {
            match std::fs::remove_dir_all(&dir) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(text(error))
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_temp_directory::TempDirectory;
    use ed25519_dalek::SigningKey;

    #[test]
    fn the_dm_onion_is_made_once_and_kept() {
        let dir = TempDirectory::new("mosh-tor-keys-dm");
        let dirs = TorDirs::under(dir.path());
        let first = Keys::open(&dirs).unwrap().dm_onion().unwrap();
        assert_eq!(Keys::open(&dirs).unwrap().dm_onion().unwrap(), first);
        let elsewhere = TempDirectory::new("mosh-tor-keys-dm-other");
        let other = Keys::open(&TorDirs::under(elsewhere.path()))
            .unwrap()
            .dm_onion()
            .unwrap();
        assert_ne!(other, first);
    }

    // Every device holding the address secret hosts the same .onion: the
    // public key of the host seed, which the link carries.
    #[test]
    fn a_contact_route_answers_on_the_public_key_of_its_seed() {
        let dir = TempDirectory::new("mosh-tor-keys-contact");
        let keys = Keys::open(&TorDirs::under(dir.path())).unwrap();
        let seed = [9; 32];
        let expected =
            OnionAddress::from_bytes(SigningKey::from_bytes(&seed).verifying_key().to_bytes());
        let name = nickname("contact-0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(keys.install(&name, &seed).unwrap(), expected);
        assert_eq!(keys.install(&name, &seed).unwrap(), expected);
        assert_eq!(keys.onion_of(&name).unwrap(), Some(expected));
    }

    #[test]
    fn a_removed_route_leaves_no_key_and_the_dm_onion_stays() {
        let dir = TempDirectory::new("mosh-tor-keys-remove");
        let dirs = TorDirs::under(dir.path());
        let keys = Keys::open(&dirs).unwrap();
        let dm = keys.dm_onion().unwrap();
        let name = nickname("contact-old").unwrap();
        keys.install(&name, &[3; 32]).unwrap();

        keys.remove(&name).unwrap();

        let reopened = Keys::open(&dirs).unwrap();
        assert_eq!(reopened.onion_of(&name).unwrap(), None);
        assert_eq!(reopened.dm_onion().unwrap(), dm);
    }
}
