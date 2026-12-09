//! A Moss onion that answers from a script and records what it was asked,
//! so what the call onion keeps and closes is tested without relays. Hold
//! `MOSS_TEST_LOCK` while a runtime with it runs.
use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::sync::MutexGuard;

use super::*;

/// What the scripted onion answers.
pub struct OnionScript {
    /// The addresses opened rendezvous get, in order; none left fails.
    pub rendezvous: VecDeque<String>,
    /// A relay that redeems the caller's tokens is known.
    pub fast_relay: bool,
    /// The code a paid route returns.
    pub paid: i32,
    /// The code a route returns.
    pub route: i32,
    /// What Moss_LastError says of the last failure.
    pub refusal: Option<String>,
    asked: Vec<String>,
}

impl OnionScript {
    pub fn new(rendezvous: &[&str]) -> Self {
        Self {
            rendezvous: rendezvous.iter().map(|&address| address.into()).collect(),
            fast_relay: false,
            paid: MOSS_OK,
            route: MOSS_OK,
            refusal: None,
            asked: Vec::new(),
        }
    }
}

static SCRIPT: Mutex<Option<OnionScript>> = Mutex::new(None);

fn script() -> MutexGuard<'static, Option<OnionScript>> {
    SCRIPT.lock().unwrap_or_else(|error| error.into_inner())
}

/// Records one request and answers with what `answer` reads off the script.
fn ask<T>(request: String, answer: impl FnOnce(&mut OnionScript) -> T) -> T {
    let mut held = script();
    let script = held.as_mut().expect("an onion script is installed");
    script.asked.push(request);
    answer(script)
}

/// What Moss was asked since the last take, in order.
pub fn onion_asked() -> Vec<String> {
    script()
        .as_mut()
        .map(|script| std::mem::take(&mut script.asked))
        .unwrap_or_default()
}

fn text(name: *const c_char) -> String {
    match name.is_null() {
        true => "-".into(),
        // SAFETY: the caller passes a NUL-terminated string it keeps alive.
        false => unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned(),
    }
}

extern "C" {
    fn strdup(text: *const c_char) -> *mut c_char;
}

/// `text` as a heap string `Moss_Free` releases; NULL for none.
fn heap_string(text: Option<String>) -> *mut c_char {
    match text {
        Some(text) => {
            let text = CString::new(text).expect("a text without NUL");
            // SAFETY: strdup copies into malloc'd memory, as Moss's C.free expects.
            unsafe { strdup(text.as_ptr()) }
        }
        None => std::ptr::null_mut(),
    }
}

/// The next scripted address as a heap string `Moss_Free` releases.
fn next_rendezvous(script: &mut OnionScript) -> *mut c_char {
    heap_string(script.rendezvous.pop_front())
}

unsafe extern "C" fn last_error(_: MossHandle) -> *mut c_char {
    let held = script();
    heap_string(held.as_ref().and_then(|script| script.refusal.clone()))
}

unsafe extern "C" fn open_rendezvous(
    _: MossHandle,
    _: *const c_char,
    _: i32,
    _: i32,
) -> *mut c_char {
    ask("rendezvous".into(), next_rendezvous)
}

unsafe extern "C" fn open_fast_rendezvous(
    _: MossHandle,
    _: *const c_char,
    _: i32,
    _: *const c_char,
    _: i32,
) -> *mut c_char {
    ask("fast rendezvous".into(), |script| match script.fast_relay {
        true => next_rendezvous(script),
        false => std::ptr::null_mut(),
    })
}

unsafe extern "C" fn open_route(
    _: MossHandle,
    _: *const c_char,
    remote: *const c_char,
    relays: i32,
    _: i32,
    _: i32,
) -> i32 {
    ask(
        format!("route to {} over {relays}", text(remote)),
        |script| script.route,
    )
}

unsafe extern "C" fn open_paid_route(
    _: MossHandle,
    _: *const c_char,
    remote: *const c_char,
    relays: i32,
    _: i32,
    _: *const c_char,
    _: i32,
) -> i32 {
    let request = format!("paid route to {} over {relays}", text(remote));
    ask(request, |script| script.paid)
}

unsafe extern "C" fn close_rendezvous(_: MossHandle, address: *const c_char) -> i32 {
    ask(format!("close rendezvous {}", text(address)), |_| MOSS_OK)
}

unsafe extern "C" fn retire_rendezvous(_: MossHandle, address: *const c_char) -> i32 {
    ask(format!("retire rendezvous {}", text(address)), |_| MOSS_OK)
}

unsafe extern "C" fn close_route(_: MossHandle, route: *const c_char) -> i32 {
    ask(format!("close route {}", text(route)), |_| MOSS_OK)
}

unsafe extern "C" fn send(_: MossHandle, route: *const c_char, _: *const u8, _: i32) -> i32 {
    ask(format!("send on {}", text(route)), |_| MOSS_OK)
}

unsafe extern "C" fn route_relays(_: MossHandle, _: *const c_char) -> *mut c_char {
    std::ptr::null_mut()
}

impl MossFfiRuntime {
    /// Answer every onion call of this runtime's nodes from `script`.
    pub fn script_onion(&mut self, script: OnionScript) {
        *self::script() = Some(script);
        self.last_error = Some(last_error);
        self.onion_calls = Some(OnionCallSymbols {
            open_rendezvous,
            close_rendezvous,
            retire_rendezvous,
            open_route,
            send,
            close_route,
            route_relays,
            fast: Some(FastRouteSymbols {
                open_rendezvous: open_fast_rendezvous,
                open_route: open_paid_route,
            }),
        });
    }
}
