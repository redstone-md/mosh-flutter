use super::*;

const FINGERPRINT: &str = "AABBCCDDEEFF00112233445566778899";

fn parsed(raw: &str) -> Result<ParsedGroupInvite, String> {
    ParsedGroupInvite::parse(raw).map_err(|error| error.to_string())
}

fn invite(mesh_id: &str, group_id: &str, label: Option<&str>) -> ParsedGroupInvite {
    ParsedGroupInvite {
        inviter: None,
        inviter_signed: false,
        mesh_id: mesh_id.into(),
        group_id: group_id.into(),
        creator_fingerprint: FINGERPRINT.into(),
        label: label.map(Into::into),
    }
}

mod parse {
    use super::*;

    #[test]
    fn an_invite_with_a_name() {
        let raw = format!("mosh://group?mesh=m&group=g&name=Friends#fp={FINGERPRINT}");
        assert_eq!(parsed(&raw), Ok(invite("m", "g", Some("Friends"))));
    }

    #[test]
    fn an_invite_without_a_name() {
        let raw = format!("mosh://group?mesh=m&group=g#fp={FINGERPRINT}");
        assert_eq!(parsed(&raw), Ok(invite("m", "g", None)));
    }

    #[test]
    fn a_name_of_spaces() {
        let raw = format!("mosh://group?mesh=m&group=g&name=%20%20#fp={FINGERPRINT}");
        assert_eq!(parsed(&raw), Ok(invite("m", "g", None)));
    }

    #[test]
    fn a_lowercase_fingerprint() {
        let raw = format!(
            "mosh://group?mesh=m&group=g#fp={}",
            FINGERPRINT.to_ascii_lowercase()
        );
        assert_eq!(parsed(&raw), Ok(invite("m", "g", None)));
    }

    #[test]
    fn text_that_is_not_a_url() {
        assert_eq!(
            parsed("not an invite"),
            Err("invalid group invite: relative URL without a base".into())
        );
    }

    #[test]
    fn another_scheme() {
        let raw = format!("https://group?mesh=m&group=g#fp={FINGERPRINT}");
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: wrong scheme".into())
        );
    }

    #[test]
    fn another_kind_of_mosh_link() {
        let raw = format!("mosh://channel?mesh=m&group=g#fp={FINGERPRINT}");
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: wrong scheme".into())
        );
    }

    #[test]
    fn no_mesh() {
        let raw = format!("mosh://group?group=g#fp={FINGERPRINT}");
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: missing mesh".into())
        );
    }

    #[test]
    fn an_empty_group() {
        let raw = format!("mosh://group?mesh=m&group=#fp={FINGERPRINT}");
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: missing group".into())
        );
    }

    #[test]
    fn no_fingerprint() {
        assert_eq!(
            parsed("mosh://group?mesh=m&group=g"),
            Err("invalid group invite: missing creator fingerprint".into())
        );
    }

    #[test]
    fn a_fingerprint_one_character_short() {
        let raw = format!("mosh://group?mesh=m&group=g#fp={}", &FINGERPRINT[1..]);
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: fingerprint must be 32 hex chars".into())
        );
    }

    #[test]
    fn a_fingerprint_that_is_not_hex() {
        let raw = format!("mosh://group?mesh=m&group=g#fp={}", "Z".repeat(32));
        assert_eq!(
            parsed(&raw),
            Err("invalid group invite: fingerprint must be 32 hex chars".into())
        );
    }
}

mod build_invite_uri {
    use super::*;

    #[test]
    fn a_group_with_a_name() {
        assert_eq!(
            build_invite_uri("m", "g", FINGERPRINT, &Some("Friends".into())),
            format!("mosh://group?mesh=m&group=g&name=Friends#fp={FINGERPRINT}")
        );
    }

    #[test]
    fn a_group_without_a_name() {
        assert_eq!(
            build_invite_uri("m", "g", FINGERPRINT, &None),
            format!("mosh://group?mesh=m&group=g#fp={FINGERPRINT}")
        );
    }

    #[test]
    fn an_empty_name() {
        assert_eq!(
            build_invite_uri("m", "g", FINGERPRINT, &Some(String::new())),
            format!("mosh://group?mesh=m&group=g#fp={FINGERPRINT}")
        );
    }

    #[test]
    fn a_name_with_spaces_and_cyrillic() {
        assert_eq!(
            build_invite_uri("m", "g", FINGERPRINT, &Some("Наш чат".into())),
            format!(
                "mosh://group?mesh=m&group=g&name=%D0%9D%D0%B0%D1%88+%D1%87%D0%B0%D1%82#fp={FINGERPRINT}"
            )
        );
    }

    #[test]
    fn a_built_invite_reads_back() {
        let uri = build_invite_uri("m", "g", FINGERPRINT, &Some("Наш чат".into()));
        assert_eq!(parsed(&uri), Ok(invite("m", "g", Some("Наш чат"))));
    }

    #[test]
    fn a_signed_invite_reads_back_with_its_inviter() {
        let account = SigningKey::from_bytes(&[7; 32]);
        let onion = crate::onion_address::OnionAddress::from_bytes([9; 32]);
        let inviter = RoomMember::new(AccountId::of_signer(&account), Some(onion));
        let uri = build_signed_invite_uri("m", "g", FINGERPRINT, &None, &inviter, &account);

        let read = parsed(&uri).unwrap();
        assert_eq!(read.inviter, Some(inviter));
        assert!(read.inviter_signed);
    }
}

mod sanitize_label_str {
    use super::*;

    #[test]
    fn a_name_of_spaces() {
        assert_eq!(sanitize_label_str("   ".into()), None);
    }

    #[test]
    fn a_padded_name() {
        assert_eq!(
            sanitize_label_str("  Friends \n".into()),
            Some("Friends".into())
        );
    }

    #[test]
    fn a_name_at_the_limit() {
        let name = "a".repeat(MAX_LABEL_LEN);
        assert_eq!(sanitize_label_str(name.clone()), Some(name));
    }

    #[test]
    fn a_name_one_character_over() {
        assert_eq!(
            sanitize_label_str("a".repeat(MAX_LABEL_LEN + 1)),
            Some("a".repeat(MAX_LABEL_LEN))
        );
    }

    #[test]
    fn a_name_over_the_limit_in_cyrillic() {
        assert_eq!(
            sanitize_label_str("ж".repeat(MAX_LABEL_LEN + 1)),
            Some("ж".repeat(MAX_LABEL_LEN))
        );
    }
}
