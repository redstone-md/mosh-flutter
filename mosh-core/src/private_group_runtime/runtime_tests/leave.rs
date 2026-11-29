//! A leave as the members who stay take it: its signed statement outlives
//! the epoch it was made in.
use super::*;
use crate::moss_ffi::after_next_test_publish;
use crate::sender_auth::SenderProof;
use std::sync::atomic::{AtomicBool, Ordering};

/// The frame `leaver` sends on leaving: its proposal and its signed statement.
fn leave_of(view: &MemberView, leaver: &mut MlsSessionCrypto) -> ControlEnvelope {
    let statement = departure::leave::LeaveStatement {
        leaving_group: view.group_id.clone(),
        epoch: leaver.epoch().unwrap(),
    };
    let proof = SenderProof::sign(
        &SigningKey::from_bytes(&[6; 32]),
        leaver,
        &OrgContext {
            org_pubkey: "",
            mesh_id: &view.session().mesh_id,
            channel_kind: &view.control_channel,
        },
        serde_json::to_vec(&statement).unwrap(),
    )
    .unwrap();
    ControlEnvelope::SelfRemove {
        group_id: view.group_id.clone(),
        from_fingerprint: leaver.fingerprint(),
        proposal_b64: encode(&leaver.leave_proposal_bytes().unwrap()),
        leave_statement_b64: Some(encode(&serde_json::to_vec(&proof).unwrap())),
        name_state_proof_b64: None,
    }
}

/// A view whose session is the group's admin, as its MLS creator is.
fn admin_view(listen_port: u16) -> MemberView {
    let mut view = MemberView::open(listen_port);
    let session = view.runtime.groups.get_mut(&view.group_id).unwrap();
    session.is_admin = true;
    session.current_admin_fingerprint = session.crypto.fingerprint();
    view
}

/// Move the session's group one epoch on by admitting somebody.
fn admit_someone(view: &mut MemberView) {
    let mut eve = MlsSessionCrypto::new("eve").unwrap();
    let package = eve.key_package_bytes().unwrap();
    let session = view.runtime.groups.get_mut(&view.group_id).unwrap();
    session.crypto.add_members(&[package.as_slice()]).unwrap();
}

/// Whether delivering `frame` made the session publish anything.
fn answered(view: &mut MemberView, frame: &ControlEnvelope) -> bool {
    let published = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&published);
    let _watch = after_next_test_publish(move || seen.store(true, Ordering::SeqCst));
    view.deliver(frame);
    published.load(Ordering::SeqCst)
}

#[test]
fn a_leave_stated_in_an_earlier_epoch_is_still_committed() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let mut view = admin_view(42399);
    let mut cleo = std::mem::replace(&mut view.cleo, MlsSessionCrypto::new("spare").unwrap());
    let leave = leave_of(&view, &mut cleo);
    let leaver = hex::encode(cleo.signer_public());

    // The group moves on before anyone is handed the notice.
    admit_someone(&mut view);
    view.deliver(&leave);

    let members = view.session().crypto.member_signers();
    assert_eq!(members.len(), 3, "the leaver's leaf is removed");
    assert!(!members.contains(&leaver));
}

#[test]
fn a_member_confirms_a_leave_only_once_its_tree_has_dropped_the_leaf() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let mut view = admin_view(42400);
    let mut cleo = std::mem::replace(&mut view.cleo, MlsSessionCrypto::new("spare").unwrap());
    let leave = leave_of(&view, &mut cleo);
    view.deliver(&leave);
    assert_eq!(view.session().crypto.member_count(), 2, "committed");

    // The leaver cannot see the commit, so it sends the notice again.
    assert!(answered(&mut view, &leave), "the removal is confirmed");

    // A member that has not caught up with the leaver's epoch knows nothing
    // of the leaf either, and its silence keeps the notice going.
    let mut behind = admin_view(42401);
    let mut stranger = MlsSessionCrypto::new("stranger").unwrap();
    stranger.create_group().unwrap();
    for _ in 0..4 {
        let mut next = MlsSessionCrypto::new("next").unwrap();
        let package = next.key_package_bytes().unwrap();
        stranger.add_members(&[package.as_slice()]).unwrap();
    }
    let later = leave_of(&behind, &mut stranger);
    assert!(!answered(&mut behind, &later));
}

#[test]
fn a_committer_behind_the_leavers_epoch_waits_instead_of_forking() {
    let _guard = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    drain_received_messages();
    let mut view = admin_view(42402);
    // The group moved on without us: a commit we have not seen yet.
    let mut eve = MlsSessionCrypto::new("eve").unwrap();
    let package = eve.key_package_bytes().unwrap();
    let added = view.dane.add_members(&[package.as_slice()]).unwrap();
    view.cleo.process_commit(&added.commit_bytes).unwrap();
    let mut cleo = std::mem::replace(&mut view.cleo, MlsSessionCrypto::new("spare").unwrap());
    let leave = leave_of(&view, &mut cleo);
    let epoch = view.session().crypto.epoch();

    view.deliver(&leave);

    assert_eq!(view.session().crypto.epoch(), epoch, "no commit of ours");
    assert_eq!(view.session().crypto.member_count(), 3);
}
