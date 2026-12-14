//! A join that never saw its Welcome leaves nothing a restart trips over,
//! on an installation that has a device identity, as every phone does.
use super::super::{state_tests::*, *};
use crate::conversation::history::History;
use crate::device_link::identity::DeviceIdentity;
use crate::private_dm_runtime::tests::{fresh_store, temp_store};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

fn rows(store: &Persistence) -> Vec<contracts::PersistedSession> {
    History::new(DM_HISTORY).stored_conversations(store)
}

/// Bob with a store and a device identity, joined to Alice's invitation
/// and still waiting for her Welcome.
fn waiting_joiner(
    dir: &TempDirectory,
) -> (Arc<MemoryNet>, Arc<Persistence>, PrivateDmRuntime, String) {
    let store = fresh_store(&dir.path().join("history.redb"), [62; 32]);
    let net = MemoryNet::new();
    net.link_both(ALICE_ID, BOB_ID, PeerTransport::Direct);
    let mut alice = runtime_on(&net, ALICE_ID);
    let mut bob =
        PrivateDmRuntime::with_transport(net.endpoint(BOB_ID), temp_store(), Some(store.clone()));
    let invite = invite(&mut alice);
    accept(&mut bob, &invite);
    let identity = DeviceIdentity::open(store.clone(), BOB_ID).unwrap();
    let session = bob.session_mut(&invite.session_id).unwrap();
    session.refresh_device_identity(&identity).unwrap();
    (net, store, bob, invite.session_id)
}

// Regression: the device identity gave the waiting joiner a membership,
// and with one every repeat of its KeyPackage saved the session record
// with no MLS group. A restart then failed with "crypto restore failed:
// MLS group not initialized" and kept the row, at every launch.
#[test]
fn a_joiner_that_repeats_its_key_package_saves_no_record_before_the_welcome() {
    let dir = TempDirectory::new("mosh-unjoined-record");
    let (_net, store, mut bob, session_id) = waiting_joiner(&dir);

    bob.publish_prepared_join(&session_id).unwrap();

    assert!(
        rows(&store).is_empty(),
        "no record goes to disk before the Welcome"
    );
}

// Rows such builds left behind are deleted at the next launch.
#[test]
fn a_record_saved_before_the_welcome_is_dropped_at_rehydrate() {
    let dir = TempDirectory::new("mosh-unjoined-record-old");
    let (net, store, bob, session_id) = waiting_joiner(&dir);
    let (record, snapshot) = bob.session_ref(&session_id).unwrap().transition().unwrap();
    store
        .keep_dm_transition(&session_id, &record, &snapshot)
        .unwrap();
    store.sync().unwrap();
    assert_eq!(rows(&store).len(), 1, "the row an older build wrote");
    drop(bob);

    let mut revived =
        PrivateDmRuntime::with_transport(net.endpoint(BOB_ID), temp_store(), Some(store.clone()));
    revived.rehydrate();

    assert!(revived.list_sessions().unwrap().sessions.is_empty());
    assert!(rows(&store).is_empty(), "the dead row is deleted");
}
