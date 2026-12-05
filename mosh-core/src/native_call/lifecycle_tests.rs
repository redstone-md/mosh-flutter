use super::*;
use crate::account_id::AccountId;
use crate::private_dm_runtime::transport::{
    memory::MemoryNet, CallPackets, PeerTransport, PublishError,
};

#[test]
fn a_started_hub_applies_a_prepared_call() {
    let hub = Hub::new(MemoryNet::new().endpoint("local")).unwrap();
    hub.prepare(pending("call"), Choices::default()).unwrap();
    assert!(hub.snapshot("dm", "call").is_some());
}

fn pending(id: &str) -> Context {
    Context {
        session_id: "dm".into(),
        call_id: id.into(),
        superseded: None,
        active: false,
        caller: true,
        caller_signer: "caller".into(),
        callee_signer: None,
        peer: None,
    }
}

#[test]
fn ending_a_call_before_its_preparation_is_applied_rejects_it() {
    let state = Arc::new(Mutex::new(State::default()));
    let hub = Arc::new(Hub {
        state: state.clone(),
    });
    let client = hub.clone();
    let preparing = std::thread::spawn(move || client.prepare(pending("call"), Choices::default()));
    let deadline = Instant::now() + Duration::from_secs(2);
    while state.lock().unwrap().revision == 0 {
        assert!(Instant::now() < deadline, "preparation was not admitted");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut locked = state.lock().unwrap();
    // Publish the ended call and obsolete ACK together, without an intermediate state.
    locked.context = None;
    locked.applied = locked.revision;
    drop(locked);
    assert_eq!(
        preparing.join().unwrap().unwrap_err(),
        "call ended while applying devices"
    );
}

/// A pick saved in settings may name a device under an id this engine does
/// not use. It must not count as a lost microphone.
#[test]
fn a_pick_the_engine_does_not_list_means_its_default() {
    let mut state = State {
        context: Some(pending("call")),
        prepared: true,
        ..Default::default()
    };
    let listed = |id: &str| types::Device {
        id: id.into(),
        name: id.into(),
        stable: true,
    };
    state.snapshot.inputs = vec![listed("mic")];
    state.snapshot.outputs = vec![listed("speaker")];
    let hub = Hub {
        state: Arc::new(Mutex::new(state)),
    };
    let choices = Choices {
        microphone: true,
        input: Some("an id only the recorder knows".into()),
        output: Some("wasapi:speaker".into()),
        ..Default::default()
    };
    hub.choices("dm", "call", choices, false).unwrap();
    let snapshot = hub.snapshot("dm", "call").unwrap();
    assert_eq!(snapshot.input, None);
    assert_eq!(snapshot.output.as_deref(), Some("speaker"));
    assert!(snapshot.microphone_requested);
}

/// Unmuting sends the call's pick again. A microphone that disappeared stays
/// the pick, so the owner keeps it off instead of opening another device.
#[test]
fn the_pick_a_call_has_is_kept_when_the_engine_lost_it() {
    let mut state = State {
        context: Some(pending("call")),
        prepared: true,
        ..Default::default()
    };
    state.choices.input = Some("unplugged".into());
    state.snapshot.outputs = vec![types::Device {
        id: "speaker".into(),
        name: "speaker".into(),
        stable: true,
    }];
    let hub = Hub {
        state: Arc::new(Mutex::new(state)),
    };
    let unmute = Choices {
        microphone: true,
        input: Some("unplugged".into()),
        ..Default::default()
    };
    hub.choices("dm", "call", unmute, false).unwrap();
    let snapshot = hub.snapshot("dm", "call").unwrap();
    assert_eq!(snapshot.input.as_deref(), Some("unplugged"));
}

#[test]
fn choices_show_in_the_snapshot_without_waiting_for_the_owner() {
    let mut state = State {
        context: Some(pending("call")),
        prepared: true,
        ..Default::default()
    };
    state.choices.microphone = true;
    state.snapshot.microphone_requested = true;
    // No owner thread runs, so nothing is ever applied.
    let hub = Hub {
        state: Arc::new(Mutex::new(state)),
    };
    let choices = Choices {
        camera: true,
        input: Some("coreaudio:mic".into()),
        ..Default::default()
    };
    hub.choices("dm", "call", choices, false).unwrap();
    let snapshot = hub.snapshot("dm", "call").unwrap();
    assert!(!snapshot.microphone_requested);
    assert!(snapshot.camera_requested);
    assert_eq!(snapshot.input.as_deref(), Some("mic"));
}

#[test]
fn prepare_waits_for_initial_preferences_and_repeated_bind_preserves_choices() {
    let state = Arc::new(Mutex::new(State::default()));
    let hub = Hub {
        state: state.clone(),
    };
    let transport = MemoryNet::new().endpoint("local");
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        worker::run(state, transport);
    });
    let choices = Choices {
        microphone: true,
        input: Some("saved-mic".into()),
        output: Some("saved-speaker".into()),
        ..Default::default()
    };
    hub.prepare(pending("call"), choices).unwrap();
    let snapshot = hub.snapshot("dm", "call").unwrap();
    assert_eq!(snapshot.call_id, "call");
    assert_eq!(snapshot.input.as_deref(), Some("saved-mic"));
    assert_eq!(snapshot.output.as_deref(), Some("saved-speaker"));
    hub.prepare(pending("call"), Choices::default()).unwrap();
    assert!(hub.snapshot("dm", "call").unwrap().microphone_requested);
    drop(hub);
    worker.join().unwrap();
}

#[test]
fn new_call_cannot_inherit_capture_consent_or_accept_stale_commands() {
    let hub = Hub {
        state: Arc::new(Mutex::new(State {
            context: Some(pending("old")),
            prepared: true,
            choices: Choices {
                camera: true,
                microphone: true,
                microphone_allowed: true,
                ..Default::default()
            },
            ..Default::default()
        })),
    };
    hub.sync(Some(pending("new")), Vec::new());
    let state = hub.state.lock().unwrap();
    assert!(!state.prepared);
    assert!(!state.choices.camera && !state.choices.microphone_allowed);
    drop(state);
    assert!(hub.choices("dm", "old", Choices::default(), false).is_err());
    assert!(hub.choices("dm", "new", Choices::default(), false).is_err());
}

#[test]
fn rejected_worker_preparation_and_choices_return_an_error() {
    let state = Arc::new(Mutex::new(State::default()));
    let hub = Hub {
        state: state.clone(),
    };
    let transport = MemoryNet::new().endpoint("local");
    let worker = std::thread::spawn(move || worker::run(state, transport));
    let mut context = pending("call");
    context.active = true;
    // The owner cannot negotiate an active caller without its selected receiver.
    assert!(hub.prepare(context, Choices::default()).is_err());
    assert!(hub.snapshot("dm", "call").unwrap().failed);
    assert!(hub
        .choices("dm", "call", Choices::default(), false)
        .is_err());
    drop(hub);
    worker.join().unwrap();
}

/// A transport whose call packet drain holds the owner inside a step until
/// released, the way a slow Moss or engine call does.
struct Holding {
    entered: std::sync::mpsc::Sender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl DmTransport for Holding {
    fn open_room(&self, _: &str, _: &[String], _: u16, _: Option<String>) -> Result<(), String> {
        Ok(())
    }
    fn close_room(&self, _: &str, _: &[String], _: &str) {}
    fn publish(&self, _: &str, _: &str, _: &[u8]) -> Result<(), PublishError> {
        Ok(())
    }
    fn connect_peer(&self, _: &AccountId) -> Result<(), String> {
        Ok(())
    }
    fn reach(&self, _: &AccountId) -> PeerTransport {
        PeerTransport::None
    }
    fn reach_in(&self, _: &AccountId, _: &crate::conversation::mesh::MeshInfo) -> PeerTransport {
        PeerTransport::None
    }
    fn local_account(&self) -> Option<AccountId> {
        None
    }
    fn mesh_info(&self) -> Option<crate::conversation::mesh::MeshInfo> {
        None
    }
    fn drain(&self) -> Vec<crate::moss_ffi::MossReceivedMessage> {
        Vec::new()
    }
    fn call_packets(&self) -> Option<&dyn CallPackets> {
        Some(self)
    }
}

impl CallPackets for Holding {
    fn enable_call_packets(&self) -> Result<(), String> {
        Ok(())
    }
    fn send_call_packet(&self, _: &AccountId, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn drain_call_packets(&self) -> Vec<crate::moss_ffi::MossReceivedMessage> {
        if self.entered.send(()).is_ok() {
            let _ = self.release.lock().unwrap().recv();
        }
        Vec::new()
    }
}

#[test]
fn a_control_does_not_wait_out_a_running_owner_step() {
    use std::sync::mpsc::channel;
    let limit = Duration::from_secs(5);
    let state = Arc::new(Mutex::new(State::default()));
    let hub = Arc::new(Hub {
        state: state.clone(),
    });
    let (entered, held) = channel();
    let (release, released) = channel();
    let transport = Arc::new(Holding {
        entered,
        release: Mutex::new(released),
    });
    let worker = std::thread::spawn(move || worker::run(state, transport));
    held.recv_timeout(limit).expect("the owner never stepped");

    // The step is held. Preparation is admitted at once and then waits for
    // the owner; the mute that follows it must not.
    let (preparing, client) = (hub.clone(), hub.clone());
    let prepared =
        std::thread::spawn(move || preparing.prepare(pending("call"), Choices::default()));
    let (done, muted) = channel();
    std::thread::spawn(move || {
        let choices = Choices {
            microphone: true,
            ..Default::default()
        };
        while client
            .choices("dm", "call", choices.clone(), false)
            .is_err()
        {
            std::thread::yield_now(); // Until the preparation is admitted.
        }
        let _ = done.send(client.snapshot("dm", "call"));
    });
    let snapshot = muted
        .recv_timeout(limit)
        .expect("the control waited for the held step");
    assert!(snapshot.unwrap().microphone_requested);

    drop(release); // Lets this and every later step through.
    prepared.join().unwrap().unwrap();
    assert!(hub.snapshot("dm", "call").unwrap().microphone_requested);
    drop(hub);
    worker.join().unwrap();
}
