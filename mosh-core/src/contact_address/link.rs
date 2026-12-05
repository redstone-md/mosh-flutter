//! `mosh://contact/` links (ADR 0056, "Link format").
use super::keys::{AddressKeys, Route};
use crate::org_envelope::{self, OrgContext, OrgSigned};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

pub(crate) const PREFIX: &str = "mosh://contact/";
/// Version 2 names one onion per installation (ADR 0056).
const VERSION: u8 = 2;
/// The link carries a request wake handle after the host keys.
const WAKE_FLAG: u8 = 1;
/// Version, flags, the address and sealing keys and the host count.
const FIXED_BYTES: usize = 2 + 32 * 2 + 1;
const SIGNATURE_BYTES: usize = 64;
/// The most installations one link names (ADR 0056, "Limits"); the roster
/// has no cap of its own, so a larger account gets no link.
pub(crate) const MAX_HOSTS: usize = 16;
pub(crate) const MAX_NAME_BYTES: usize = 128;

/// A verified contact link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContactLink {
    pub address_key: [u8; 32],
    pub seal_key: [u8; 32],
    /// The onion service key of every installation that hosts the
    /// address, in installation order. An opener reaches each of them.
    pub hosts: Vec<[u8; 32]>,
    /// Where an opener wakes the owner's phones; none in links from
    /// before request wakes.
    pub wake_handle: Option<[u8; 32]>,
    pub name: String,
}

impl ContactLink {
    /// The link for these keys and owner name, naming the onion of each of
    /// `installations`. Signatures are deterministic, so every device
    /// holding the same secret and roster renders the same link.
    pub fn render(
        keys: &AddressKeys,
        name: &str,
        installations: &[String],
    ) -> Result<String, String> {
        Self::render_sealed_to(keys, keys.seal_public, name, installations)
    }

    /// The link for these keys with `seal_key` as the key openers seal to.
    /// Only [`Self::render`] passes the address's own; tests forge others.
    pub(crate) fn render_sealed_to(
        keys: &AddressKeys,
        seal_key: [u8; 32],
        name: &str,
        installations: &[String],
    ) -> Result<String, String> {
        let hosts = hosts_of(keys, installations)?;
        rendered(keys, seal_key, &hosts, Some(keys.wake_handle()), name)
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let encoded = raw.strip_prefix(PREFIX).ok_or("not a contact link")?;
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| "invalid contact link encoding")?;
        if URL_SAFE_NO_PAD.encode(&bytes) != encoded {
            return Err("noncanonical contact link".into());
        }
        let link = fields(&bytes)?;
        let signed_len = bytes.len() - SIGNATURE_BYTES;
        org_envelope::verify(
            &OrgSigned {
                payload: bytes[..signed_len].to_vec(),
                peer_id: hex::encode(link.address_key),
                sig: bytes[signed_len..].to_vec(),
            },
            &context(&link.route().room()),
        )
        .map_err(|error| error.to_string())?;
        Ok(link)
    }

    pub fn route(&self) -> Route {
        Route::of(&self.address_key)
    }
}

/// The onion service key of each installation, in a fixed order.
pub(super) fn hosts_of(
    keys: &AddressKeys,
    installations: &[String],
) -> Result<Vec<[u8; 32]>, String> {
    let mut installations = installations.to_vec();
    installations.sort();
    installations.dedup();
    if installations.is_empty() || installations.len() > MAX_HOSTS {
        return Err("a contact link names 1 to 16 installations".into());
    }
    Ok(installations
        .iter()
        .map(|installation| keys.host_of(installation).verifying_key().to_bytes())
        .collect())
}

/// The signed link for `keys`, carrying `wake_handle` under the flag when
/// there is one.
pub(super) fn rendered(
    keys: &AddressKeys,
    seal_key: [u8; 32],
    hosts: &[[u8; 32]],
    wake_handle: Option<[u8; 32]>,
    name: &str,
) -> Result<String, String> {
    let name = truncate_name(name.trim());
    if name.is_empty() {
        return Err("contact address needs an owner name".into());
    }
    let flags = if wake_handle.is_some() { WAKE_FLAG } else { 0 };
    let mut bytes = vec![VERSION, flags];
    bytes.extend(keys.address_public());
    bytes.extend(seal_key);
    bytes.push(hosts.len() as u8);
    bytes.extend(hosts.iter().flatten());
    bytes.extend(wake_handle.into_iter().flatten());
    bytes.push(name.len() as u8);
    bytes.extend(name.as_bytes());
    Ok(encode(keys, &keys.route(), bytes))
}

/// Reads the fields of a link payload; the signature is checked afterwards.
fn fields(bytes: &[u8]) -> Result<ContactLink, String> {
    let flags = bytes.get(1).copied().unwrap_or(0);
    let count = usize::from(bytes.get(FIXED_BYTES - 1).copied().unwrap_or(0));
    let hosts_end = FIXED_BYTES + 32 * count;
    let header = hosts_end + if flags == WAKE_FLAG { 32 } else { 0 };
    if bytes.len() < header + 1 + SIGNATURE_BYTES
        || bytes[0] != VERSION
        || flags & !WAKE_FLAG != 0
        || !(1..=MAX_HOSTS).contains(&count)
    {
        return Err("unsupported contact link".into());
    }
    let name_len = usize::from(bytes[header]);
    if !(1..=MAX_NAME_BYTES).contains(&name_len)
        || bytes.len() != header + 1 + name_len + SIGNATURE_BYTES
    {
        return Err("invalid contact link length".into());
    }
    let name = &bytes[header + 1..header + 1 + name_len];
    let key = |start: usize| -> [u8; 32] { bytes[start..start + 32].try_into().expect("32 bytes") };
    Ok(ContactLink {
        address_key: key(2),
        seal_key: key(34),
        hosts: (FIXED_BYTES..hosts_end).step_by(32).map(key).collect(),
        wake_handle: (flags == WAKE_FLAG).then(|| key(hosts_end)),
        name: String::from_utf8(name.to_vec()).map_err(|_| "contact name is not UTF-8")?,
    })
}

/// The signing context: an empty organization, the route and a context
/// string no invitation or sender proof uses.
fn context(room: &str) -> OrgContext<'_> {
    OrgContext {
        org_pubkey: "",
        mesh_id: room,
        channel_kind: "contact-address-v1",
    }
}

pub(super) fn encode(keys: &AddressKeys, route: &Route, mut bytes: Vec<u8>) -> String {
    let room = route.room();
    let signature = org_envelope::sign(&keys.sign, &context(&room), &bytes).sig;
    bytes.extend(signature);
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// The longest prefix of `name` within the link's name limit that ends on a
/// character boundary.
pub(crate) fn truncate_name(name: &str) -> &str {
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
