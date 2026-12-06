//! Fault injection hooks used by runtime behavior tests.
use super::*;

static TEST_PUBLISH_FAILURE: Mutex<Option<(Option<String>, TestPublishOutcome)>> = Mutex::new(None);

enum TestPublishOutcome {
    Injected(String),
    Code(i32),
    Accepted(Box<dyn FnOnce() + Send>),
}

pub struct TestPublishFailureGuard;

fn arm_test_publish(channel: Option<&str>, outcome: TestPublishOutcome) -> TestPublishFailureGuard {
    *TEST_PUBLISH_FAILURE
        .lock()
        .expect("test publish failure lock poisoned") = Some((channel.map(str::to_owned), outcome));
    TestPublishFailureGuard
}

pub fn fail_next_test_publish(message: &str) -> TestPublishFailureGuard {
    arm_test_publish(None, TestPublishOutcome::Injected(message.to_string()))
}

/// Refuse one application channel while allowing unrelated protocol traffic.
pub fn fail_next_test_publish_on(channel: &str, message: &str) -> TestPublishFailureGuard {
    arm_test_publish(
        Some(channel),
        TestPublishOutcome::Injected(message.to_string()),
    )
}

pub fn no_peers_next_test_publish() -> TestPublishFailureGuard {
    arm_test_publish(None, TestPublishOutcome::Code(MOSS_ERR_NO_PEERS))
}

pub(crate) fn after_next_test_publish(
    accepted: impl FnOnce() + Send + 'static,
) -> TestPublishFailureGuard {
    arm_test_publish(None, TestPublishOutcome::Accepted(Box::new(accepted)))
}

pub(super) fn tolerate_unmeshed_test_node(
    result: Result<(), MossFfiError>,
) -> Result<(), MossFfiError> {
    match result {
        Err(error) if error.is_no_peers() => Ok(()),
        other => other,
    }
}

/// A room frame as published: the room, the channel and the payload.
type RoomFrame = (String, String, Vec<u8>);

/// Every room frame published while a [`RoomPublishes`] is alive.
static ROOM_PUBLISHES: Mutex<Option<Vec<RoomFrame>>> = Mutex::new(None);

/// Records each room frame this process publishes, as an observer in the
/// room would receive it beside the publishing node's id.
pub struct RoomPublishes;

pub fn record_room_publishes() -> RoomPublishes {
    *ROOM_PUBLISHES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
    RoomPublishes
}

impl RoomPublishes {
    /// The frames published so far in `room`, as (channel, payload).
    pub fn in_room(&self, room: &str) -> Vec<(String, Vec<u8>)> {
        ROOM_PUBLISHES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .flatten()
            .filter(|(published, _, _)| published == room)
            .map(|(_, channel, payload)| (channel.clone(), payload.clone()))
            .collect()
    }
}

impl Drop for RoomPublishes {
    fn drop(&mut self) {
        *ROOM_PUBLISHES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub(super) fn record_room_publish(room: &str, channel: &str, payload: &[u8]) {
    if let Some(log) = ROOM_PUBLISHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        log.push((room.to_string(), channel.to_string(), payload.to_vec()));
    }
}

/// The armed outcome for one publish, already turned into what the publish
/// should return. `None` means nothing was armed and the call goes to Moss.
pub(super) fn take_test_publish_outcome(channel: &str) -> Option<Result<(), MossFfiError>> {
    // The announcer thread publishes on its own schedule; a fault armed for
    // the next publish means the test's own.
    if channel == crate::node_addresses::ADDRESS_CHANNEL {
        return None;
    }
    let mut fault = TEST_PUBLISH_FAILURE
        .lock()
        .expect("test publish failure lock poisoned");
    if fault
        .as_ref()
        .is_some_and(|(target, _)| target.as_deref().is_some_and(|target| target != channel))
    {
        return None;
    }
    fault.take().map(|(_, outcome)| match outcome {
        TestPublishOutcome::Injected(message) => Err(MossFfiError::InjectedPublishFailure(message)),
        TestPublishOutcome::Code(code) => check_publish_code(code),
        TestPublishOutcome::Accepted(accepted) => {
            accepted();
            Ok(())
        }
    })
}

impl Drop for TestPublishFailureGuard {
    fn drop(&mut self) {
        *TEST_PUBLISH_FAILURE
            .lock()
            .expect("test publish failure lock poisoned") = None;
    }
}

// A keyless-node fault affects only the requesting test thread; background
// device services cannot consume it.
thread_local! {
    static TEST_PUBLIC_KEY_UNAVAILABLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub struct TestPublicKeyUnavailableGuard(std::marker::PhantomData<std::rc::Rc<()>>);

/// Make this thread's next `public_key_hex` call return `None`.
pub fn public_key_unavailable_next_node() -> TestPublicKeyUnavailableGuard {
    TEST_PUBLIC_KEY_UNAVAILABLE.set(true);
    TestPublicKeyUnavailableGuard(std::marker::PhantomData)
}

pub(super) fn take_test_public_key_unavailable() -> bool {
    TEST_PUBLIC_KEY_UNAVAILABLE.replace(false)
}

impl Drop for TestPublicKeyUnavailableGuard {
    fn drop(&mut self) {
        TEST_PUBLIC_KEY_UNAVAILABLE.set(false);
    }
}

/// What a recording runtime's nodes were told since the last take, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeStep {
    Start,
    Relay(bool),
}

static NATIVE_STEPS: Mutex<Vec<NativeStep>> = Mutex::new(Vec::new());

fn note_step(step: NativeStep) {
    NATIVE_STEPS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(step);
}

unsafe extern "C" fn record_onion_relay(_handle: MossHandle, enabled: i32, _kbps: i32) -> i32 {
    note_step(NativeStep::Relay(enabled == 1));
    MOSS_OK
}

unsafe extern "C" fn record_start(_handle: MossHandle) -> i32 {
    note_step(NativeStep::Start);
    MOSS_OK
}

/// What tests read back from a node.
impl MossNode {
    /// Whether the node is in `room` on Moss.
    pub(crate) fn in_room(&self, room: &str) -> bool {
        self.native
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .registrations
            .rooms
            .contains(room)
    }

    /// The config JSON this node was initialized with.
    pub(crate) fn birth_config(&self) -> &str {
        &self.config_json
    }
}

impl MossFfiRuntime {
    /// Record every relay consent this runtime's nodes are given instead of
    /// handing it to Moss. Hold `MOSS_TEST_LOCK` while reading the record.
    pub(crate) fn record_onion_relay(&mut self) {
        self.set_onion_relay = Some(record_onion_relay);
        take_native_steps();
    }

    /// Record every start instead of starting the native node, in the same
    /// record as the relay consents.
    pub(crate) fn record_starts(&mut self) {
        self.start = record_start;
    }
}

pub(crate) fn take_native_steps() -> Vec<NativeStep> {
    std::mem::take(
        &mut *NATIVE_STEPS
            .lock()
            .unwrap_or_else(|error| error.into_inner()),
    )
}

pub(crate) fn take_onion_relay_calls() -> Vec<bool> {
    take_native_steps()
        .into_iter()
        .filter_map(|step| match step {
            NativeStep::Relay(enabled) => Some(enabled),
            NativeStep::Start => None,
        })
        .collect()
}
