use super::*;
use crate::native_call::{
    capture::{Captured, Health},
    library::MAX_PACKET,
    texture::tests::Recording,
};
use crate::private_dm_runtime::transport::memory::MemoryNet;

#[test]
fn missing_offer_marks_the_call_failed_fifteen_seconds_after_selection() {
    let started = Instant::now();
    let mut context = Context {
        session_id: "dm".into(),
        call_id: "call".into(),
        superseded: None,
        active: false,
        caller: false,
        caller_signer: "caller".into(),
        callee_signer: Some("callee".into()),
        peer: Some("remote".into()),
    };
    let mut owner = Owner::new(MemoryNet::new().endpoint("local"));
    let mut state = State::default();
    owner.negotiate(&context, &mut state, started).unwrap();
    assert!(!state.snapshot.failed);
    context.active = true;
    let selected = started + Duration::from_secs(60);
    owner.negotiate(&context, &mut state, selected).unwrap();
    assert!(!state.snapshot.failed);
    owner
        .negotiate(&context, &mut state, selected + Duration::from_secs(14))
        .unwrap();
    assert!(!state.snapshot.failed);
    owner
        .negotiate(&context, &mut state, selected + Duration::from_secs(15))
        .unwrap();
    assert!(state.snapshot.failed);
}

#[test]
fn a_frame_prepared_before_the_camera_stops_is_not_presented() {
    let mut owner = Owner::new(MemoryNet::new().endpoint("local"));
    let mut state = State {
        context: Some(outgoing("call")),
        ..Default::default()
    };
    state.snapshot.camera_requested = true; // Turned off since the frame was prepared.
    let frame = Captured {
        sequence: 7,
        width: 2,
        height: 2,
        planes: vec![0; 6],
        received: Instant::now(),
        source_age_ms: 0,
    };
    let prepared = Prepared::new(owner.generation, Arc::new(frame), Surface::default());
    owner.capture(&mut state, Some(prepared)).unwrap();
    assert!(!state.snapshot.camera);
    assert_eq!(owner.captured, 0);
}

#[test]
fn a_paused_camera_stays_chosen_and_sends_again_once_it_resumes() {
    let mut owner = Owner::new(MemoryNet::new().endpoint("local"));
    let mut state = State {
        context: Some(outgoing("call")),
        ..Default::default()
    };
    state.choices.camera = true;
    let generation = owner.generation;
    let fresh = |sequence| {
        let frame = Captured {
            sequence,
            width: 2,
            height: 2,
            planes: vec![0; 6],
            received: Instant::now(),
            source_age_ms: 0,
        };
        Prepared::new(generation, Arc::new(frame), Surface::default())
    };
    owner
        .follow(&mut state, Some(Health::Live), Some(fresh(1)))
        .unwrap();
    assert!(state.snapshot.camera);
    // Prepared just before the interruption; the peer stops seeing video.
    owner
        .follow(&mut state, Some(Health::Paused), Some(fresh(2)))
        .unwrap();
    assert!(state.choices.camera);
    assert!(!state.snapshot.camera_failed);
    assert!(!state.snapshot.camera);
    // On, though not starting: it comes back by itself.
    assert!(state.snapshot.camera_requested);
    assert!(!state.snapshot.camera_starting);
    owner
        .follow(&mut state, Some(Health::Live), Some(fresh(3)))
        .unwrap();
    assert!(state.snapshot.camera);
    assert_eq!(owner.captured, 3);
}

fn outgoing(call_id: &str) -> Context {
    Context {
        session_id: "dm".into(),
        call_id: call_id.into(),
        superseded: None,
        active: false,
        caller: true,
        caller_signer: "caller".into(),
        callee_signer: None,
        peer: None,
    }
}

#[test]
fn a_new_call_counts_sender_drops_from_zero() {
    let mut owner = Owner::new(MemoryNet::new().endpoint("local"));
    let mut state = State {
        context: Some(outgoing("first")),
        ..Default::default()
    };
    owner.synchronize(&mut state);
    // A relayed video lane drains one maximum packet per ~60 ms, so a burst
    // overflows its 96 slots before the first one leaves.
    let mut wire = owner.sender.link(&"remote".into(), &[9; 16]);
    for _ in 0..100 {
        wire.send(&[0; MAX_PACKET], false);
    }
    assert!(owner.sender.dropped() > 0);
    state.context = Some(outgoing("second"));
    owner.synchronize(&mut state);
    assert_eq!(owner.sender.dropped(), 0);
}

#[test]
fn a_new_call_opens_on_blank_textures() {
    let mut owner = Owner::new(MemoryNet::new().endpoint("local"));
    let remote = Recording::start();
    let mut state = State {
        context: Some(outgoing("first")),
        ..Default::default()
    };
    state.textures[1] = Some(remote.texture());
    owner.synchronize(&mut state);
    state.present(1, 1, &[200, 10, 10, 255], 0, Instant::now(), false);
    state.context = Some(outgoing("second"));
    owner.synchronize(&mut state);
    let frames = remote.frames();
    let (_, _, shown) = frames.last().unwrap();
    assert!(
        shown.chunks_exact(4).all(|pixel| pixel == [0, 0, 0, 255]),
        "the first call's picture stayed in the texture: {shown:?}"
    );
}
