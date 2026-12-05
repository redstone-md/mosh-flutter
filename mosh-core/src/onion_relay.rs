//! The owner's consent to relay other people's onion traffic (MOSH-176).
//!
//! A relay forwards sealed onion packets between strangers, so it is opt-in
//! and off by default. Only a desktop can give it: a phone would pay for the
//! traffic in battery and mobile data, so the core refuses the consent there
//! whatever the interface asks.
//!
//! Stored as plain JSON beside the VPN choice, for the same reasons: it is not
//! a secret, and the node it configures starts before the encrypted store is
//! needed.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::json_setting;

const FILE_NAME: &str = "onion-relay.json";

/// Whether this build runs on a phone, the one place relaying is refused.
pub const ON_PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// Consent to relay, valid for the host it was given on. Only [`Self::consent`]
/// turns it on, so a phone can never carry an enabled one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnionRelay {
    enabled: bool,
}

/// Asked to relay on a phone.
#[derive(Debug, PartialEq, Eq)]
pub struct RelayRefusedOnPhone;

impl std::fmt::Display for RelayRefusedOnPhone {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("onion relaying is available on desktop only")
    }
}

impl std::error::Error for RelayRefusedOnPhone {}

impl OnionRelay {
    pub const OFF: Self = Self { enabled: false };

    /// The owner's answer, refused when it would turn relaying on a phone.
    pub fn consent(enabled: bool, on_phone: bool) -> Result<Self, RelayRefusedOnPhone> {
        if enabled && on_phone {
            return Err(RelayRefusedOnPhone);
        }
        Ok(Self { enabled })
    }

    pub fn enabled(self) -> bool {
        self.enabled
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    enabled: bool,
}

/// The saved consent. Absent or malformed means off, and a phone reads off
/// whatever the file says.
pub fn load(config_dir: &Path, on_phone: bool) -> OnionRelay {
    json_setting::load::<Stored>(config_dir, FILE_NAME)
        .and_then(|stored| OnionRelay::consent(stored.enabled, on_phone).ok())
        .unwrap_or(OnionRelay::OFF)
}

pub fn save(config_dir: &Path, relay: OnionRelay) -> std::io::Result<()> {
    let stored = Stored {
        enabled: relay.enabled,
    };
    json_setting::save(config_dir, FILE_NAME, &stored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_temp_directory::TempDirectory;

    #[test]
    fn a_fresh_install_does_not_relay() {
        let directory = TempDirectory::new("onion-relay-fresh");
        assert_eq!(load(directory.path(), false), OnionRelay::OFF);
    }

    #[test]
    fn a_desktop_keeps_its_consent_across_launches() {
        let directory = TempDirectory::new("onion-relay-desktop");
        save(directory.path(), OnionRelay::consent(true, false).unwrap()).unwrap();
        assert!(load(directory.path(), false).enabled());
        save(directory.path(), OnionRelay::consent(false, false).unwrap()).unwrap();
        assert!(!load(directory.path(), false).enabled());
    }

    #[test]
    fn a_phone_refuses_to_relay() {
        assert_eq!(OnionRelay::consent(true, true), Err(RelayRefusedOnPhone));
        assert_eq!(OnionRelay::consent(false, true), Ok(OnionRelay::OFF));
    }

    #[test]
    fn a_phone_ignores_a_stored_consent() {
        let directory = TempDirectory::new("onion-relay-phone");
        save(directory.path(), OnionRelay::consent(true, false).unwrap()).unwrap();
        assert_eq!(load(directory.path(), true), OnionRelay::OFF);
    }
}
