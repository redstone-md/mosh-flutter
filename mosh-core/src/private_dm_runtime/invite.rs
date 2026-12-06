use super::contracts::PrivateDmRuntimeError;
use crate::account_id::AccountId;
use crate::onion_address::OnionAddress;

const INVITE_PREFIX: &str = "mosh://invite";
const TRACKER_BOOTSTRAP: &str = "default-public-trackers";
/// `crypto.fingerprint()` is 16 bytes → 32 hex chars.
const FINGERPRINT_HEX_LEN: usize = 32;
/// Account ids are 32-byte Ed25519 public keys → 64 hex chars.
const ACCOUNT_ID_HEX_LEN: usize = 64;

pub struct ParsedInvite {
    pub mesh_id: String,
    pub session_id: String,
    pub peer_address: Option<String>,
    pub fingerprint: String,
    /// Creator's account, when the invite carries one (the `moss` query
    /// key, named for the Moss id it equalled). Lets the joiner relay-send the
    /// MLS handshake to a hard-NAT creator before any direct window (or
    /// handshake reply) has taught it the peer's id. Malformed values are
    /// dropped for legacy manual invitations. Ownership proofs require this ID
    /// to match their signer; targeted admission also pins it.
    pub peer_account: Option<AccountId>,
    /// The creator's onion address (MOSH-175), so a joiner that has to stay
    /// anonymous can send its KeyPackage over Tor. The ownership proof
    /// covers it like every other field; an unreadable one is dropped.
    pub onion: Option<OnionAddress>,
}

impl ParsedInvite {
    pub fn parse(raw: &str) -> Result<Self, PrivateDmRuntimeError> {
        if raw.starts_with(super::compact_invite::PREFIX) && !raw.starts_with("mosh://invite/?") {
            return super::compact_invite::parse(raw).map_err(PrivateDmRuntimeError::InvalidInvite);
        }
        let url = url::Url::parse(raw)
            .map_err(|error| PrivateDmRuntimeError::InvalidInvite(error.to_string()))?;

        if url.scheme() != "mosh" || url.host_str() != Some("invite") {
            return Err(PrivateDmRuntimeError::InvalidInvite(
                "wrong scheme".to_string(),
            ));
        }

        let invite = Self {
            mesh_id: query(&url, "mesh")?,
            session_id: query(&url, "session")?,
            peer_address: optional_query(&url, "peer"),
            fingerprint: parse_fingerprint(url.fragment())?,
            peer_account: optional_query(&url, "moss")
                .map(|id| id.to_lowercase())
                .filter(|id| {
                    id.len() == ACCOUNT_ID_HEX_LEN
                        && id.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .map(AccountId::new),
            onion: optional_query(&url, "onion").and_then(|onion| onion.parse().ok()),
        };
        super::invite_ownership::verify_invite_owner(raw, &invite)
            .map_err(PrivateDmRuntimeError::InvalidInvite)?;
        super::invite_ownership::target_peer(raw).map_err(PrivateDmRuntimeError::InvalidInvite)?;
        super::invite_ownership::invitation_token(raw)
            .map_err(PrivateDmRuntimeError::InvalidInvite)?;
        Ok(invite)
    }
}

/// Extracts and validates the peer fingerprint from the URL fragment. Requires
/// an anchored `fp=` key (a bare `#hex` is rejected) and a 32-char hex value —
/// the fingerprint is the identity check, so a malformed invite must fail.
fn parse_fingerprint(fragment: Option<&str>) -> Result<String, PrivateDmRuntimeError> {
    let raw = fragment
        .and_then(|frag| frag.strip_prefix("fp="))
        .ok_or_else(|| PrivateDmRuntimeError::InvalidInvite("missing fingerprint".to_string()))?;
    let normalized = raw.replace('-', "").to_uppercase();
    if normalized.len() != FINGERPRINT_HEX_LEN
        || !normalized.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PrivateDmRuntimeError::InvalidInvite(
            "invalid fingerprint".to_string(),
        ));
    }
    Ok(normalized)
}

pub fn build_invite_uri(
    mesh_id: &str,
    session_id: &str,
    fingerprint: &str,
    account: Option<&AccountId>,
    onion: Option<OnionAddress>,
) -> String {
    // The account rides under `moss`, named for the Moss id it equalled.
    let moss = account
        .map(|account| format!("&moss={account}"))
        .unwrap_or_default();
    let onion = onion
        .map(|onion| format!("&onion={onion}"))
        .unwrap_or_default();
    format!("{INVITE_PREFIX}?mesh={mesh_id}&session={session_id}{moss}{onion}#fp={fingerprint}")
}

pub fn listen_address() -> String {
    TRACKER_BOOTSTRAP.to_string()
}

fn query(url: &url::Url, key: &str) -> Result<String, PrivateDmRuntimeError> {
    optional_query(url, key)
        .ok_or_else(|| PrivateDmRuntimeError::InvalidInvite(format!("missing {key}")))
}

fn optional_query(url: &url::Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "AABBCCDDEEFF00112233445566778899"; // 32 hex

    #[test]
    fn parse_accepts_a_valid_invite_and_normalizes_the_fingerprint() {
        let uri = build_invite_uri("mesh-1", "sess-1", FP, None, None);
        let parsed = ParsedInvite::parse(&uri).expect("valid invite parses");
        assert_eq!(parsed.mesh_id, "mesh-1");
        assert_eq!(parsed.session_id, "sess-1");
        assert_eq!(parsed.fingerprint, FP);
        assert_eq!(parsed.peer_account, None);
    }

    #[test]
    fn parse_roundtrips_the_creator_account() {
        let account = AccountId::new("ab".repeat(32));
        let uri = build_invite_uri("mesh-1", "sess-1", FP, Some(&account), None);
        let parsed = ParsedInvite::parse(&uri).expect("valid invite parses");
        assert_eq!(parsed.peer_account, Some(account));
    }

    #[test]
    fn parse_drops_a_malformed_moss_peer_id_without_failing() {
        for bad in ["short", &"zz".repeat(32), &"ab".repeat(33)] {
            let uri = format!("mosh://invite?mesh=m&session=s&moss={bad}#fp={FP}");
            let parsed = ParsedInvite::parse(&uri).expect("invite still parses");
            assert_eq!(parsed.peer_account, None, "{bad} must be dropped");
        }
    }

    #[test]
    fn parse_rejects_a_fragment_without_the_fp_prefix() {
        // A bare hash with no `fp=` key must not be accepted as a fingerprint.
        let uri = format!("mosh://invite?mesh=m&session=s#{FP}");
        assert!(ParsedInvite::parse(&uri).is_err());
    }

    #[test]
    fn parse_rejects_a_malformed_fingerprint() {
        let short = "mosh://invite?mesh=m&session=s#fp=AABB";
        assert!(ParsedInvite::parse(short).is_err());
        let nonhex = "mosh://invite?mesh=m&session=s#fp=ZZBBCCDDEEFF00112233445566778899";
        assert!(ParsedInvite::parse(nonhex).is_err());
    }
}
