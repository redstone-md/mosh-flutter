//! Fixtures other modules' tests build from the contact address.
use super::address::Address;
use super::keys::AddressKeys;
use super::link;

pub(crate) use super::keys::request_handle;

/// `address`'s link as builds before request wakes rendered it: no flag and
/// no handle, signed by the same address.
pub(crate) fn link_without_wake(address: &Address) -> String {
    let state = address.state.as_ref().expect("an address");
    let keys = AddressKeys::derive(&state.secret);
    link::rendered(&keys, keys.seal_public, None, &state.name).unwrap()
}
