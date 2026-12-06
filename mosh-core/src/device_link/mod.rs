//! Device identity, signed membership and private desktop linking, ADR 0029.
pub mod identity;
mod names_wire;
mod qr;
mod rooms;
pub mod roster;
mod runtime;
pub mod transport;
pub mod types;
pub mod wire;
pub use runtime::DeviceLinkRuntime;
#[cfg(test)]
mod identity_key_tests;
#[cfg(test)]
mod identity_tests;
#[cfg(test)]
mod identity_verification_tests;
#[cfg(test)]
mod protocol_tests;
#[cfg(test)]
mod rooms_tests;

pub(crate) mod account_certificate;
#[cfg(test)]
mod names_wire_tests;
#[cfg(test)]
pub(crate) mod test_support;
