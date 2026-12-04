//! The account a node serves and the network id it runs under (ADR 0059).
use super::*;
use crate::account_id::AccountId;
use crate::account_key::{replace_test_keystore, AccountKeyStore};

unsafe extern "C" fn no_public_key(_handle: MossHandle) -> *mut u8 {
    std::ptr::null_mut()
}

#[test]
fn initialization_rejects_a_node_without_a_network_id() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _restore = replace_test_keystore(None);
    let mut missing_public = MossFfiRuntime::load_default().unwrap();
    missing_public.get_public_key = no_public_key;
    assert!(Arc::new(missing_public)
        .init_node("missing-public", &node_config(0, None))
        .is_err());
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    assert!(runtime.init_node("verified", &node_config(0, None)).is_ok());
}

struct MemStore(Mutex<Option<Vec<u8>>>);

impl AccountKeyStore for MemStore {
    fn load_account_key(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save_account_key(&self, bytes: &[u8]) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(bytes.to_vec());
        Ok(())
    }
}

/// The account key signs; the node only gets a network id. Every node
/// born for one account has a new id, and none of them is the account
/// (ADR 0059).
#[test]
fn every_node_of_an_account_has_a_network_id_of_its_own() {
    let _lock = MOSS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let store = Arc::new(MemStore(Mutex::new(None)));
    let _restore = replace_test_keystore(Some(store.clone()));
    let runtime = Arc::new(MossFfiRuntime::load_default().unwrap());
    let first = runtime.init_node("first", &node_config(0, None)).unwrap();
    let second = runtime.init_node("second", &node_config(0, None)).unwrap();

    let saved = store
        .load_account_key()
        .unwrap()
        .expect("the account key is saved");
    let account = AccountId::of_signer(&crate::account_key::decode(&saved).unwrap());
    assert_eq!(first.account(), account);
    assert_eq!(second.account(), account);
    let (first_id, second_id) = (
        first.public_key_hex().unwrap(),
        second.public_key_hex().unwrap(),
    );
    assert_ne!(first_id, second_id);
    assert_ne!(first_id, account.as_str());
    assert_ne!(second_id, account.as_str());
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
