use super::*;
use crate::private_dm_runtime::CallPhase;

#[test]
fn media_retries_cannot_suppress_the_callers_selection() {
    let f = &mut Fixture::new();
    let device = f.contact.device().device_id.clone();
    let peer = f.contact.device().account_id.clone();
    let caller = hex::encode(f.peers.get(&device).unwrap().signer_public());
    let session = f.runtime.session_mut(&f.session).unwrap();
    let receiver = hex::encode(session.crypto.signer_public());
    let mut call = CallState::ringing("media-race".into(), "Contact".into());
    call.caller_signer = caller.clone();
    call.remote_peer = Some(peer.as_str().into());
    call.phase = CallPhase::Accepting;
    call.mark_offer_sent(crate::private_dm_runtime::now_ms());
    session.call = Some(call);
    let media = remote_control(
        f,
        &device,
        &peer,
        "media-race",
        100,
        json!({"Media":{"Description":{
        "binding":{"session_id":f.session,"call_id":"media-race","caller":caller,"callee":receiver,"media_session":vec![7;16]},
        "offer":true,"parameters":[1]}}}),
    );
    apply(f, media);
    let selected = remote_control(
        f,
        &device,
        &peer,
        "media-race",
        2,
        json!({"Selected":{"receiver":receiver}}),
    );
    apply(f, selected);
    assert!(f.snapshot().active_call.is_some());
}

#[test]
fn only_the_selected_leaf_can_submit_bound_native_media() {
    let f = &mut Fixture::new();
    admit_second_contact(f);
    selected_call(f);
    let peer = f.contact.device().account_id.clone();
    f.runtime
        .session_mut(&f.session)
        .unwrap()
        .call
        .as_mut()
        .unwrap()
        .remote_peer = Some(peer.as_str().into());
    let device = f.outsider.device().device_id.clone();
    let outside_peer = f.outsider.device().account_id.clone();
    let signal = json!({"Media":{"Candidates":{"nonce":vec![7;16],"candidates":["candidate"]}}});
    let unselected = remote_control(
        f,
        &device,
        &outside_peer,
        "selected-call",
        900,
        signal.clone(),
    );
    apply(f, unselected);
    assert!(f
        .runtime
        .session_ref(&f.session)
        .unwrap()
        .call
        .as_ref()
        .unwrap()
        .native_controls
        .is_empty());
    let device = f.contact.device().device_id.clone();
    let valid = remote_control(f, &device, &peer, "selected-call", 1, signal);
    apply(f, valid);
    assert_eq!(
        f.runtime
            .session_ref(&f.session)
            .unwrap()
            .call
            .as_ref()
            .unwrap()
            .native_controls
            .len(),
        1
    );
}

#[test]
fn current_removal_evidence_ends_only_the_selected_pair() {
    let f = &mut Fixture::new();
    admit_second_contact(f);
    selected_call(f);
    let removed_other = f
        .contact
        .roster()
        .revoke(&f.outsider.device().device_id, &f.contact.key())
        .unwrap();
    f.runtime
        .session_mut(&f.session)
        .unwrap()
        .membership
        .as_mut()
        .unwrap()
        .pin_roster(&removed_other)
        .unwrap();
    f.runtime.reconcile_call_authority();
    assert!(f.snapshot().active_call.is_some());
}

#[test]
fn selected_device_removal_releases_native_call() {
    let f = &mut Fixture::new();
    admit_second_contact(f);
    selected_call(f);
    let removed_selected = f
        .contact
        .roster()
        .revoke(&f.contact.device().device_id, &f.outsider.key())
        .unwrap();
    f.runtime
        .session_mut(&f.session)
        .unwrap()
        .membership
        .as_mut()
        .unwrap()
        .pin_roster(&removed_selected)
        .unwrap();
    assert!(f
        .runtime
        .session_ref(&f.session)
        .unwrap()
        .native_context()
        .is_none());
    f.runtime.reconcile_call_authority();
    f.runtime.sync_native_media();
    assert!(f.snapshot().active_call.is_none());
    assert!(f.snapshot().call_availability.is_none());
}

#[test]
fn local_removal_revokes_retained_native_call() {
    let f = &mut Fixture::new();
    selected_call(f);
    let removed = f
        .receiver
        .roster()
        .revoke(&f.receiver.device().device_id, &f.source.key())
        .unwrap();
    f.runtime
        .session_mut(&f.session)
        .unwrap()
        .membership
        .as_mut()
        .unwrap()
        .pin_roster(&removed)
        .unwrap();
    assert!(f
        .runtime
        .session_ref(&f.session)
        .unwrap()
        .native_context()
        .is_none());
    f.runtime.reconcile_call_authority();
    assert!(f.snapshot().active_call.is_none());
}

#[test]
fn reordered_camera_state_cannot_reenable_a_stopped_remote_track() {
    let f = &mut Fixture::new();
    selected_call(f);
    let device = f.contact.device().device_id.clone();
    let peer = f.contact.device().account_id.clone();
    for (sequence, enabled) in [(100, false), (99, true)] {
        let control = remote_control(
            f,
            &device,
            &peer,
            "selected-call",
            sequence,
            json!({"Media":{"Camera":{"nonce":vec![7;16],"enabled":enabled}}}),
        );
        apply(f, control);
    }
    let queued = &f
        .runtime
        .session_ref(&f.session)
        .unwrap()
        .call
        .as_ref()
        .unwrap()
        .native_controls;
    assert_eq!(queued.len(), 1);
    assert!(matches!(
        queued.front(),
        Some(crate::native_call::types::Signal::Camera { enabled: false, .. })
    ));
}

#[test]
fn a_path_signal_reaches_the_call_only_with_a_rendezvous_address() {
    let f = &mut Fixture::new();
    selected_call(f);
    let device = f.contact.device().device_id.clone();
    let peer = f.contact.device().account_id.clone();
    let signal = |onion: &str| json!({"Path":{"Onion":onion}});
    assert!(
        serde_json::from_value::<crate::native_call::types::Signal>(signal("node-2")).is_err(),
        "a node id is no rendezvous"
    );
    let address = format!(
        "{}.{}.{}",
        "ab".repeat(32),
        "cd".repeat(32),
        "ef".repeat(33)
    );
    let media = json!({ "Media": signal(&address) });
    let control = remote_control(f, &device, &peer, "selected-call", 1, media);
    apply(f, control);
    let queued = &f
        .runtime
        .session_ref(&f.session)
        .unwrap()
        .call
        .as_ref()
        .unwrap()
        .native_controls;
    assert_eq!(queued.len(), 1);
    assert!(matches!(
        queued.front(),
        Some(crate::native_call::types::Signal::Path(_))
    ));
}

#[test]
fn a_gift_of_tokens_reaches_the_call_only_as_one_route_s_worth() {
    let token = hex::encode([5; crate::plus::fast_tokens::TOKEN_SIZE]);
    let path = |tokens: Vec<&str>| json!({"Path":{"Gift":tokens}});
    let gift = |tokens: Vec<&str>| json!({ "Media": path(tokens) });
    assert!(
        serde_json::from_value::<crate::native_call::types::Signal>(path(vec![&token, "abcd"]))
            .is_err(),
        "a token of the wrong size is no token"
    );
    for (tokens, reaches) in [
        (vec![token.as_str(), token.as_str()], true),
        (vec![token.as_str(); 3], false),
    ] {
        let f = &mut Fixture::new();
        selected_call(f);
        let device = f.contact.device().device_id.clone();
        let peer = f.contact.device().account_id.clone();
        let control = remote_control(f, &device, &peer, "selected-call", 1, gift(tokens));
        apply(f, control);
        let queued = &f
            .runtime
            .session_ref(&f.session)
            .unwrap()
            .call
            .as_ref()
            .unwrap()
            .native_controls;
        assert_eq!(queued.len(), usize::from(reaches));
    }
}
