//! Context-free C callbacks deliver into the shared inbox and bounded event ring.
use super::*;
const EVENT_RING_CAPACITY: usize = 64;
static PEER_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static EVENT_LOG: Mutex<Vec<MossEvent>> = Mutex::new(Vec::new());

pub(super) unsafe extern "C" fn on_moss_message(
    channel: *const c_char,
    sender_id: *const u8,
    data: *const u8,
    len: u32,
) {
    if channel.is_null() || data.is_null() {
        return;
    }

    let channel = unsafe { std::ffi::CStr::from_ptr(channel) }
        .to_string_lossy()
        .into_owned();
    let payload = unsafe { std::slice::from_raw_parts(data, len as usize) }.to_vec();
    if channel == crate::node_addresses::ADDRESS_CHANNEL {
        // Moss hands the publisher's node key with every room frame.
        if !sender_id.is_null() {
            let publisher =
                hex::encode(unsafe { std::slice::from_raw_parts(sender_id, MOSS_PUBKEY_LEN) });
            crate::node_addresses::receive_announcement(&publisher, &payload);
        }
        return;
    }

    crate::inbox::deliver(MossReceivedMessage { channel, payload });
}

pub(super) unsafe extern "C" fn on_moss_event(event_type: i32, detail_json: *const c_char) {
    let detail = if detail_json.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(detail_json) }
            .to_string_lossy()
            .into_owned()
    };
    push_app_event(event_type, &detail);
    if event_type == 12 {
        crate::api::background::background_delivery_changed();
    }
}

pub(crate) fn connected_peer_revision() -> u64 {
    PEER_REVISION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn push_app_event(event_type: i32, detail_json: &str) {
    if matches!(event_type, 1 | 2 | 7) {
        PEER_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let epoch_millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);

    let mut log = EVENT_LOG.lock().expect("Moss event lock poisoned");
    log.push(MossEvent {
        event_type,
        detail_json: detail_json.to_string(),
        epoch_millis,
    });
    if log.len() > EVENT_RING_CAPACITY {
        let drop = log.len() - EVENT_RING_CAPACITY;
        log.drain(0..drop);
    }
}

pub(super) unsafe extern "C" fn on_stream_payload(
    peer_id: *const c_char,
    data: *const u8,
    len: u32,
) {
    if peer_id.is_null() || data.is_null() {
        return;
    }
    let peer_id = unsafe { CStr::from_ptr(peer_id) }
        .to_string_lossy()
        .into_owned();
    let payload = unsafe { std::slice::from_raw_parts(data, len as usize) }.to_vec();
    if let Some(message) = crate::stream_transport::group_message(&payload) {
        crate::inbox::deliver(message);
        return;
    }
    let channel = if crate::device_link::wire::is_device_link_packet(&payload) {
        crate::device_link::transport::LINK_CHANNEL.to_string()
    } else {
        crate::stream_transport::stream_inbox_channel(&peer_id)
    };
    crate::inbox::deliver(MossReceivedMessage { channel, payload });
}

pub fn drain_received_messages() -> Vec<MossReceivedMessage> {
    crate::inbox::drain_all()
}

pub fn snapshot_event_log() -> Vec<MossEvent> {
    EVENT_LOG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

pub fn clear_event_log() {
    EVENT_LOG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

pub fn wait_for_payload(payload: &[u8]) -> Result<MossReceivedMessage, MossFfiError> {
    let deadline = std::time::Instant::now() + Duration::from_millis(DEFAULT_WAIT_MS);

    while std::time::Instant::now() < deadline {
        if let Some(message) = drain_received_messages()
            .into_iter()
            .find(|message| message.payload == payload)
        {
            return Ok(message);
        }

        std::thread::sleep(Duration::from_millis(POLL_MS));
    }

    Err(MossFfiError::DeliveryTimeout)
}
