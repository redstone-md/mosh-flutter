use super::*;
use crate::private_group_runtime::test_store::open_test_store;

/// A promoted admin's commit waits in the roster-lag buffer until the roster
/// that promotes it lands. Nobody else may push it out: not keys outside the
/// group, which any signer can mint, and not another member flooding claims.
#[test]
fn a_flood_of_lagged_claims_cannot_evict_a_promoted_admins_commit() {
    let _guard = MOSS_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    drain_received_messages();

    let mut db_path: PathBuf = std::env::temp_dir();
    db_path.push(format!("mosh-org-roster-lag-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let persistence = Arc::new(open_test_store(&db_path));
    let _identity = crate::account_key::replace_test_keystore(Some(persistence.clone()));
    let moss = Arc::new(MossFfiRuntime::load_default().expect("moss should load"));
    let native = moss
        .init_default_node("org-roster-lag-identity", &Default::default())
        .unwrap();
    let admin_peer = native.account().into_string();
    drop(native);
    let member_b_key = SigningKey::from_bytes(&[84u8; 32]);
    let member_b = crate::account_id::AccountId::of_signer(&member_b_key).into_string();
    // Four flooding members together fill every slot of the buffer.
    let flooders: Vec<SigningKey> = (0..4u8)
        .map(|i| SigningKey::from_bytes(&[90 + i; 32]))
        .collect();
    let flooder_ids: Vec<String> = flooders
        .iter()
        .map(|key| crate::account_id::AccountId::of_signer(key).into_string())
        .collect();
    let member_c = hex::encode([0x85u8; 32]);
    let member_e = hex::encode([0x87u8; 32]);
    let put_roster = |version: u64, b_role: &str| {
        let mut members = vec![
            serde_json::json!({"moss_peer_id": admin_peer, "name": "a", "role": "admin"}),
            serde_json::json!({"moss_peer_id": member_b, "name": "b", "role": b_role}),
            serde_json::json!({"moss_peer_id": member_c, "name": "c", "role": "member"}),
            serde_json::json!({"moss_peer_id": member_e, "name": "e", "role": "member"}),
        ];
        members.extend(
            flooder_ids
                .iter()
                .map(|id| serde_json::json!({"moss_peer_id": id, "name": "f", "role": "member"})),
        );
        let mut doc = serde_json::json!({
            "org_pubkey": org_key_hex(),
            "org_name": "acme",
            "version": version,
            "members": members,
        });
        let bytes = org_roster::sign_roster(&mut doc, &org_key()).unwrap();
        persistence.put_org_roster(&org_key_hex(), &bytes).unwrap();
    };
    put_roster(1, "member");
    let mut runtime =
        PrivateGroupRuntime::from_shared(moss, temp_store(), Some(persistence.clone()));
    let group_id = runtime
        .create_group(CreateGroupRequest {
            label: None,
            display_name: "Alice".to_string(),
            listen_port: 0,
            static_peer: None,
            org_pubkey: Some(org_key_hex()),
        })
        .unwrap()
        .group_id;

    // B and the flooders join; B then authors a real commit adding C.
    let mut b_crypto = MlsSessionCrypto::new(&member_b).unwrap();
    let (control_channel, mesh_id) = {
        let session = runtime.groups.get_mut(&group_id).unwrap();
        let add_b = session
            .crypto
            .add_members(&[b_crypto.key_package_bytes().unwrap().as_slice()])
            .unwrap();
        b_crypto
            .join_welcome(&add_b.welcome_bytes, &add_b.tree_bytes)
            .unwrap();
        for id in &flooder_ids {
            let mut flooder = MlsSessionCrypto::new(id).unwrap();
            let add = session
                .crypto
                .add_members(&[flooder.key_package_bytes().unwrap().as_slice()])
                .unwrap();
            b_crypto.process_commit(&add.commit_bytes).unwrap();
        }
        (session.control_channel.clone(), session.mesh_id.clone())
    };
    let mut c_crypto = MlsSessionCrypto::new(&member_c).unwrap();
    let b_commit = b_crypto
        .add_members(&[c_crypto.key_package_bytes().unwrap().as_slice()])
        .unwrap();
    let lagged = |key: &SigningKey, commit: &[u8]| {
        let envelope = ControlEnvelope::Commit {
            admission_binding: None,
            group_id: group_id.clone(),
            from_fingerprint: crate::account_id::AccountId::of_signer(key).into_string(),
            commit_b64: encode(commit),
            roster_version: Some(2),
        };
        MossReceivedMessage {
            channel: control_channel.clone(),
            payload: org_signed_control(key, &control_channel, &mesh_id, &envelope),
        }
    };

    let mut e_crypto = MlsSessionCrypto::new(&member_e).unwrap();
    let b_second = b_crypto
        .add_members(&[e_crypto.key_package_bytes().unwrap().as_slice()])
        .unwrap();
    // Control frames skip the replay set, so the first commit can arrive
    // several times before the second; repeats must not take B's slots.
    let mut frames: Vec<_> = (0..ROSTER_LAG_PER_SENDER)
        .map(|_| lagged(&member_b_key, &b_commit.commit_bytes))
        .collect();
    frames.push(lagged(&member_b_key, &b_second.commit_bytes));
    for seed in 0..ROSTER_LAG_CAP as u8 {
        frames.push(lagged(&SigningKey::from_bytes(&[seed; 32]), b"junk"));
        for flooder in &flooders {
            frames.push(lagged(flooder, &[seed]));
        }
    }
    let session = runtime.groups.get_mut(&group_id).unwrap();
    for frame in frames {
        let _ = session.handle_moss_message(frame);
    }

    put_roster(2, "admin");
    session.sync_roster_state(now_ms());
    assert_eq!(
        session.crypto.member_count(),
        8,
        "the promoted admin's two commits add C, then E"
    );
    let _ = std::fs::remove_file(&db_path);
}
