//! Snowflake: Tor's own Go client, loaded as a library of its own
//! (`mosh-snowflake/`, ADR 0061). It serves the SOCKS5 port itself, so here
//! is only finding the library, opening it once and asking for the port.
//!
//! A Go library cannot be unloaded, so once opened it stays for the life of
//! the process, and its port with it. A connection through the port ends
//! when arti closes its side.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libloading::Library;

#[cfg(target_os = "windows")]
const LIBRARY_NAME: &str = "moshsnowflake.dll";
#[cfg(target_os = "macos")]
const LIBRARY_NAME: &str = "libmoshsnowflake.dylib";
/// Embedded as a framework (scripts/snowflake-prepare-ios.mjs), like Moss.
#[cfg(target_os = "ios")]
const LIBRARY_NAME: &str = "Frameworks/MoshSnowflake.framework/MoshSnowflake";
#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
const LIBRARY_NAME: &str = "libmoshsnowflake.so";

/// Where `scripts/snowflake-prepare.mjs` leaves the library in a checkout.
const RUNTIME_DIR: &str = "snowflake-runtime";

type Start = unsafe extern "C" fn(*const std::os::raw::c_char) -> std::os::raw::c_int;

/// Whether this build carries the library.
pub(super) fn available() -> bool {
    found(&candidates()).is_some()
}

/// The loopback port of the running client, started on first use. From
/// now on it takes only connections that carry `word` among their bridge
/// settings ([`super::Gate`]).
pub(super) fn port(word: &str) -> Result<SocketAddr, String> {
    let word = std::ffi::CString::new(word).map_err(|error| error.to_string())?;
    static OPENED: OnceLock<Result<Library, String>> = OnceLock::new();
    let library = OPENED
        .get_or_init(|| open(&candidates()))
        .as_ref()
        .map_err(Clone::clone)?;
    // SAFETY: the symbol is the library's own export, of this signature
    // (mosh-snowflake/main.go). It copies the word before it returns, and
    // `word` lives until then.
    let port = unsafe {
        let start = library
            .get::<Start>(b"MoshSnowflake_Start\0")
            .map_err(|error| error.to_string())?;
        start(word.as_ptr())
    };
    match u16::try_from(port) {
        Ok(port) if port != 0 => Ok(SocketAddr::from((Ipv4Addr::LOCALHOST, port))),
        _ => Err("snowflake could not open its port".to_string()),
    }
}

fn open(candidates: &[PathBuf]) -> Result<Library, String> {
    let path = found(candidates).ok_or("snowflake is not part of this build")?;
    // SAFETY: the library is ours, built from mosh-snowflake/ and shipped
    // inside the app; loading it runs the Go runtime's start and no more.
    unsafe { Library::new(path) }.map_err(|error| error.to_string())
}

fn found(candidates: &[PathBuf]) -> Option<&PathBuf> {
    candidates.iter().find(|path| present(path))
}

/// Android's linker resolves the bare name against the app's
/// nativeLibraryDir, which the file system cannot see: only dlopen tells.
fn present(path: &Path) -> bool {
    #[cfg(target_os = "android")]
    if path == Path::new(LIBRARY_NAME) {
        // SAFETY: as in `open`.
        return unsafe { Library::new(path) }.is_ok();
    }
    path.exists()
}

/// Beside the executable in a packaged app; under the checkout's
/// `snowflake-runtime/` from the repo root or a crate dir otherwise.
fn candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(target_os = "android")]
    candidates.push(PathBuf::from(LIBRARY_NAME));
    if let Some(beside) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(Path::parent)
    {
        candidates.push(beside.join(LIBRARY_NAME));
    }
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current.join(RUNTIME_DIR).join(LIBRARY_NAME));
        candidates.push(current.join("..").join(RUNTIME_DIR).join(LIBRARY_NAME));
    }
    candidates
}
