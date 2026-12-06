use crate::account_id::AccountId;

/// Join-flow verification code the member dictates to the admin over the
/// trusted channel: first 12 hex of the account id, chunked by 4 (spec §10).
pub fn confirmation_code(account: &AccountId) -> String {
    let head: String = account.as_str().chars().take(12).collect();
    head.as_bytes()
        .chunks(4)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_code_chunks_first_12_hex() {
        assert_eq!(
            confirmation_code(&"a1b2c3d4e5f6ffff".into()),
            "a1b2-c3d4-e5f6"
        );
    }
}
