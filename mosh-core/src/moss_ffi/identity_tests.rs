//! The Moss identity a node runs under: it must be verifiable and
//! captured, and the keystore callbacks and test overrides keep it.
use super::*;

unsafe extern "C" fn no_public_key(_handle: MossHandle) -> *mut u8 {
    std::ptr::null_mut()
}

unsafe extern "C" fn ignore_keystore(
    _load: Option<KeyStoreLoadCallback>,
    _save: Option<KeyStoreSaveCallback>,
) -> i32 {
    MOSS_OK
}

#[test]
fn initialization_rejects_an_unverifiable_or_uncaptured_identity() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    let mut missing_public = MossFfiRuntime::load_default().unwrap();
    missing_public.get_public_key = no_public_key;
    assert!(Arc::new(missing_public)
        .init_node("missing-public", &node_config(0, None))
        .is_err());
    let mut missing_signer = MossFfiRuntime::load_default().unwrap();
    missing_signer.uninstall_keystore().unwrap();
    missing_signer.set_key_store = ignore_keystore;
    assert!(Arc::new(missing_signer)
        .init_node("missing-signer", &node_config(0, None))
        .is_err());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    assert!(runtime.init_node("verified", &node_config(0, None)).is_ok());
}

struct MemStore(Mutex<Option<Vec<u8>>>);

impl MossKeyStore for MemStore {
    fn load_identity(&self) -> Option<Vec<u8>> {
        self.0.lock().unwrap().clone()
    }
    fn save_identity(&self, bytes: &[u8]) {
        *self.0.lock().unwrap() = Some(bytes.to_vec());
    }
}

#[test]
fn node_signers_are_the_actual_generated_or_loaded_moss_identity() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let first = runtime.init_node("first", &node_config(0, None)).unwrap();
    let second = runtime.init_node("second", &node_config(0, None)).unwrap();
    assert_ne!(first.public_key_hex(), second.public_key_hex());
    for node in [&first, &second] {
        assert_eq!(
            node.public_key_hex().unwrap(),
            hex::encode(node.identity_signer().unwrap().verifying_key().to_bytes())
        );
    }
    set_moss_keystore(Arc::new(MemStore(Mutex::new(None))));
    let saved = runtime.init_node("saved", &node_config(0, None)).unwrap();
    let loaded = runtime.init_node("loaded", &node_config(0, None)).unwrap();
    assert_eq!(saved.public_key_hex(), loaded.public_key_hex());
    assert_eq!(
        loaded.public_key_hex().unwrap(),
        hex::encode(loaded.identity_signer().unwrap().verifying_key().to_bytes())
    );
}

#[test]
fn keystore_callbacks_round_trip_identity() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    set_moss_keystore(Arc::new(MemStore(Mutex::new(None))));

    // Nothing stored yet: probe returns 0.
    assert_eq!(unsafe { keystore_load(std::ptr::null_mut(), 0) }, 0);

    let identity = [7u8; 40];
    unsafe { keystore_save(identity.as_ptr(), identity.len() as u32) };

    // Probe reports the stored size.
    let size = unsafe { keystore_load(std::ptr::null_mut(), 0) };
    assert_eq!(size, identity.len() as u32);

    // Real read copies the bytes into the buffer.
    let mut buffer = vec![0u8; size as usize];
    let read = unsafe { keystore_load(buffer.as_mut_ptr(), buffer.len() as u32) };
    assert_eq!(read, identity.len() as u32);
    assert_eq!(buffer, identity);
}

#[test]
fn global_test_overrides_restore_nonempty_prior_state_on_unwind() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore_store = replace_test_keystore(None);
    let _restore_env = RestoreDebugRecordDir(std::env::var_os("MOSH_DEBUG_RECORD_DIR"));
    set_moss_keystore(Arc::new(MemStore(Mutex::new(Some(vec![9; 40])))));
    std::env::set_var("MOSH_DEBUG_RECORD_DIR", "prior recording directory");

    let result = std::panic::catch_unwind(|| {
        let _restore_store = replace_test_keystore(None);
        let _restore_env = RestoreDebugRecordDir(std::env::var_os("MOSH_DEBUG_RECORD_DIR"));
        set_moss_keystore(Arc::new(MemStore(Mutex::new(Some(vec![7; 40])))));
        std::env::set_var("MOSH_DEBUG_RECORD_DIR", "temporary recording directory");
        std::panic::resume_unwind(Box::new("exercise cleanup during unwinding"));
    });
    assert!(result.is_err());
    assert_eq!(
        std::env::var_os("MOSH_DEBUG_RECORD_DIR"),
        Some("prior recording directory".into())
    );
    let mut buffer = [0; 40];
    assert_eq!(
        unsafe { keystore_load(buffer.as_mut_ptr(), buffer.len() as u32) },
        40
    );
    assert_eq!(buffer, [9; 40]);
}

#[test]
fn keyless_node_fault_is_scoped_to_the_requesting_thread() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    let node = Arc::new(
        moss.init_node("keyless-isolation", &node_config(0, None))
            .unwrap(),
    );
    assert!(node.public_key_hex().is_some());
    let _fault = public_key_unavailable_next_node();
    let background = node.clone();
    assert!(
        std::thread::spawn(move || background.public_key_hex())
            .join()
            .unwrap()
            .is_some(),
        "background device services cannot consume another test's keyless-node fault"
    );
    assert!(node.public_key_hex().is_none());
    assert!(node.public_key_hex().is_some());
}
