//! Contact address routes on the DM transport (ADR 0056). The owner hosts
//! its address as an onion service; an opener joins it by dialling that
//! onion. Frames still go through [`super::DmTransport::publish`] and arrive
//! through [`super::DmTransport::drain`]: an opener's frame reaches only the
//! hosts, a host's only the openers listening on that reply channel.
use crate::contact_address::ContactAddressError;

pub trait ContactRoutes {
    /// Host `room` under the onion service key derived from `seed`, taking
    /// frames on `channels`.
    fn host(
        &self,
        room: &str,
        seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError>;

    /// Reach the host of `room` whose onion service key is `host_public`,
    /// listening on `channels`.
    fn join(
        &self,
        room: &str,
        host_public: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError>;

    /// The inverse of [`ContactRoutes::host`] and [`ContactRoutes::join`].
    /// A host that leaves forgets the route's key for good.
    fn leave(&self, room: &str, channels: &[String]);
}
