//! Fixtures other modules' tests build from the contact address.
use super::address::Address;
use super::keys::AddressKeys;
use super::link;
use super::{lock, shared_book};
use crate::conversation::now_ms;
use crate::persistence::Persistence;
use std::sync::Arc;

pub(crate) use super::keys::request_handle;

/// `address`'s link as builds before request wakes rendered it: no flag and
/// no handle, signed by the same address.
pub(crate) fn link_without_wake(address: &Address) -> String {
    let state = address.state.as_ref().expect("an address");
    let keys = AddressKeys::derive(&state.secret);
    link::rendered(&keys, keys.seal_public, None, &state.name).unwrap()
}

/// One sync round each way between two stores' books, every page of it,
/// standing in for the device metadata a device-link runtime carries.
pub(crate) fn sync_books(first: &Arc<Persistence>, second: &Arc<Persistence>) {
    let books = [first, second].map(|store| shared_book(store).unwrap());
    let now = now_ms();
    for (into, from) in [(0, 1), (1, 0)] {
        let mut after = None;
        loop {
            let page = lock(&books[from]).export_sync(after.as_deref(), now);
            match lock(&books[into]).merge_sync(page, now).unwrap() {
                Some(next) => after = Some(next),
                None => break,
            }
        }
    }
}
