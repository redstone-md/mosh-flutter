//! Moss C ABI and checked symbol/return-value conversion.
use super::*;

pub(super) type MessageCallback = unsafe extern "C" fn(*const c_char, *const u8, *const u8, u32);
pub(super) type EventCallback = unsafe extern "C" fn(i32, *const c_char);
pub(super) type MossInit =
    unsafe extern "C" fn(*const c_char, *const u8, *const c_char) -> MossHandle;
pub(super) type MossStart = unsafe extern "C" fn(MossHandle) -> i32;
pub(super) type MossStop = unsafe extern "C" fn(MossHandle) -> i32;
pub(super) type MossSubscribe = unsafe extern "C" fn(MossHandle, *const c_char) -> i32;
pub(super) type MossJoinRoom =
    unsafe extern "C" fn(MossHandle, *const c_char, *const u8, u32) -> i32;
pub(super) type MossRoomChannel =
    unsafe extern "C" fn(MossHandle, *const c_char, *const c_char) -> i32;
pub(super) type MossRoomPeerDiscovery =
    unsafe extern "C" fn(MossHandle, *const c_char, i32, *const c_char) -> i32;
pub(super) type MossPublishRoom =
    unsafe extern "C" fn(MossHandle, *const c_char, *const c_char, *const u8, u32) -> i32;
pub(super) type MossConnect = unsafe extern "C" fn(MossHandle, *const c_char) -> i32;
pub(super) type MossPublish =
    unsafe extern "C" fn(MossHandle, *const c_char, *const u8, u32) -> i32;
pub(super) type MossSetCallback = unsafe extern "C" fn(MossHandle, Option<MessageCallback>) -> i32;
pub(super) type MossSetEventCallback =
    unsafe extern "C" fn(MossHandle, Option<EventCallback>) -> i32;
pub(super) type MossGetMeshInfo = unsafe extern "C" fn(MossHandle) -> *mut c_char;
pub(super) type MossGetNatType = unsafe extern "C" fn(MossHandle) -> *mut c_char;
pub(super) type MossGetPublicKey = unsafe extern "C" fn(MossHandle) -> *mut u8;
pub(super) type MossFree = unsafe extern "C" fn(*mut c_void);
pub(super) type KeyStoreLoadCallback = unsafe extern "C" fn(*mut u8, u32) -> u32;
pub(super) type KeyStoreSaveCallback = unsafe extern "C" fn(*const u8, u32);
pub(super) type MossSetKeyStore =
    unsafe extern "C" fn(Option<KeyStoreLoadCallback>, Option<KeyStoreSaveCallback>) -> i32;

pub(super) type MossVersionFn = unsafe extern "C" fn() -> *mut c_char;
pub(super) type MossLastErrorFn = unsafe extern "C" fn(MossHandle) -> *mut c_char;
pub(super) type MossPeerRttFn = unsafe extern "C" fn(MossHandle, *const c_char) -> i64;
pub(super) type MossOpenStreamFn = unsafe extern "C" fn(MossHandle, *const c_char, u32) -> i32;
pub(super) type MossSendStreamFn =
    unsafe extern "C" fn(MossHandle, *const c_char, u32, *const u8, u32) -> i32;
// Callback shape mirrors moss's MossStreamCallback C typedef: a heap-allocated
// peer-id string (hex) and the payload bytes; the caller frees both copies.
pub(super) type StreamCallback = unsafe extern "C" fn(*const c_char, *const u8, u32);
pub(super) type MossOnStreamFn =
    unsafe extern "C" fn(MossHandle, u32, Option<StreamCallback>) -> i32;
pub(super) type MossSendToPeerFn =
    unsafe extern "C" fn(MossHandle, *const c_char, *const u8, i32) -> i32;
pub(super) type PacketCallback = unsafe extern "C" fn(*const u8, *const u8, u32);
pub(super) type MossSetPacketCallbackFn =
    unsafe extern "C" fn(MossHandle, Option<PacketCallback>) -> i32;
pub(super) type MossSetActivityModeFn = unsafe extern "C" fn(MossHandle, i32) -> i32;
/// `Moss_SetOnionRelay`: handle, consent (0 or 1) and budget in KiB/s (0 = Moss default).
pub(super) type MossSetOnionRelayFn = unsafe extern "C" fn(MossHandle, i32, i32) -> i32;
/// `Moss_OpenOnionRendezvous`: handle, the other end's address (or NULL),
/// distinct operators (0 or 1), timeout in ms; the address as a Moss heap
/// string, or NULL.
pub(super) type MossOpenOnionRendezvousFn =
    unsafe extern "C" fn(MossHandle, *const c_char, i32, i32) -> *mut c_char;
/// `Moss_OpenOnionRendezvousRoute`: handle, local and remote addresses,
/// relay count (0 = 2), distinct operators (0 or 1), timeout in ms.
pub(super) type MossOpenOnionRendezvousRouteFn =
    unsafe extern "C" fn(MossHandle, *const c_char, *const c_char, i32, i32, i32) -> i32;
/// `Moss_OpenOnionFastRendezvous`: as `Moss_OpenOnionRendezvous`, with the
/// hex issuer key id of the caller's tokens before the timeout.
pub(super) type MossOpenOnionFastRendezvousFn =
    unsafe extern "C" fn(MossHandle, *const c_char, i32, *const c_char, i32) -> *mut c_char;
/// `Moss_OpenOnionRendezvousRouteWithTokens`: as
/// `Moss_OpenOnionRendezvousRoute`, with comma-separated hex tokens, one per
/// relay, before the timeout.
pub(super) type MossOpenOnionPaidRouteFn = unsafe extern "C" fn(
    MossHandle,
    *const c_char,
    *const c_char,
    i32,
    i32,
    *const c_char,
    i32,
) -> i32;
/// `Moss_CloseOnionRendezvous`, `Moss_RetireOnionRendezvous` and
/// `Moss_CloseOnionRoute`: handle and a name.
pub(super) type MossCloseOnionFn = unsafe extern "C" fn(MossHandle, *const c_char) -> i32;
/// `Moss_OnionRouteRelays`: handle and the route's name; a JSON heap string.
pub(super) type MossOnionRouteRelaysFn =
    unsafe extern "C" fn(MossHandle, *const c_char) -> *mut c_char;

/// The rendezvous routes calls use (MOSH-179). A library has all of them or
/// none.
#[derive(Clone, Copy)]
pub(super) struct OnionCallSymbols {
    pub open_rendezvous: MossOpenOnionRendezvousFn,
    pub close_rendezvous: MossCloseOnionFn,
    /// `Moss_RetireOnionRendezvous` (MOSH-191).
    pub retire_rendezvous: MossCloseOnionFn,
    pub open_route: MossOpenOnionRendezvousRouteFn,
    pub send: MossSendToPeerFn,
    pub close_route: MossCloseOnionFn,
    pub route_relays: MossOnionRouteRelaysFn,
    /// Routes paid with tokens at fast relays (MOSH-180), when the library
    /// has them.
    pub fast: Option<FastRouteSymbols>,
}

#[derive(Clone, Copy)]
pub(super) struct FastRouteSymbols {
    pub open_rendezvous: MossOpenOnionFastRendezvousFn,
    pub open_route: MossOpenOnionPaidRouteFn,
}

impl OnionCallSymbols {
    pub(super) fn load(library: &Library) -> Option<Self> {
        Some(Self {
            open_rendezvous: try_load_symbol(library, b"Moss_OpenOnionRendezvous\0")?,
            close_rendezvous: try_load_symbol(library, b"Moss_CloseOnionRendezvous\0")?,
            retire_rendezvous: try_load_symbol(library, b"Moss_RetireOnionRendezvous\0")?,
            open_route: try_load_symbol(library, b"Moss_OpenOnionRendezvousRoute\0")?,
            send: try_load_symbol(library, b"Moss_SendOnion\0")?,
            close_route: try_load_symbol(library, b"Moss_CloseOnionRoute\0")?,
            route_relays: try_load_symbol(library, b"Moss_OnionRouteRelays\0")?,
            fast: FastRouteSymbols::load(library),
        })
    }
}

impl FastRouteSymbols {
    fn load(library: &Library) -> Option<Self> {
        Some(Self {
            open_rendezvous: try_load_symbol(library, b"Moss_OpenOnionFastRendezvous\0")?,
            open_route: try_load_symbol(library, b"Moss_OpenOnionRendezvousRouteWithTokens\0")?,
        })
    }
}

#[cfg(target_os = "android")]
pub(super) type MossNotifyNetworkChangedFn = unsafe extern "C" fn(MossHandle) -> i32;

pub(super) fn load_symbol<T: Copy>(library: &Library, name: &[u8]) -> Result<T, MossFfiError> {
    let symbol: Symbol<T> =
        unsafe { library.get(name) }.map_err(|_| MossFfiError::Symbol(symbol_name(name)))?;

    Ok(*symbol)
}

pub(super) fn try_load_symbol<T: Copy>(library: &Library, name: &[u8]) -> Option<T> {
    unsafe { library.get::<T>(name) }.ok().map(|symbol| *symbol)
}

pub(super) fn c_string(value: &str) -> Result<CString, MossFfiError> {
    CString::new(value).map_err(|_| MossFfiError::InvalidCString(value.to_string()))
}

pub(super) fn check_code(name: &'static str, code: i32) -> Result<(), MossFfiError> {
    if code == MOSS_OK {
        Ok(())
    } else {
        Err(MossFfiError::Operation { name, code })
    }
}

pub(super) fn check_publish_code(code: i32) -> Result<(), MossFfiError> {
    match code {
        c if c == MOSS_OK => Ok(()),
        c if c == MOSS_ERR_NO_PEERS => Err(MossFfiError::NoPeers),
        other => Err(MossFfiError::Operation {
            name: "publish",
            code: other,
        }),
    }
}

fn symbol_name(name: &[u8]) -> String {
    let name = name.strip_suffix(&[0]).unwrap_or(name);

    String::from_utf8_lossy(name).into_owned()
}

pub(super) fn take_heap_string(ptr: *mut c_char, free: &MossFree) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let value = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { free(ptr as *mut c_void) };
    Some(value)
}
