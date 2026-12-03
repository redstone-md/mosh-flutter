//! Anonymous rooms on the DM transport (ADR 0056). A contact address is
//! hosted as one; an opener joins it as a guest. Frames still go through
//! [`super::DmTransport::publish`] and arrive through
//! [`super::DmTransport::drain`].
use super::MossDmTransport;
use crate::contact_address::ContactAddressError;
use crate::moss_ffi::MossFfiError;
use crate::org_envelope::{self, OrgContext, OrgSigned};

/// Moss's answer for a node without pinned cores (`MOSS_ERR_CONFIG_INVALID`).
const CONFIG_INVALID: i32 = -8;

pub trait AnonymousRooms {
    /// Host `room` under the host key derived from `seed`, listening on
    /// `channels`.
    fn host(
        &self,
        room: &str,
        seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError>;

    /// Reach the hosts of `room` whose records verify under `host_public`,
    /// listening on `channels`.
    fn join(
        &self,
        room: &str,
        host_public: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError>;

    /// The inverse of [`AnonymousRooms::host`] and [`AnonymousRooms::join`].
    fn leave(&self, room: &str, channels: &[String]);

    /// Signs `payload` with this installation's Moss identity, which is what
    /// an opener proves to the owner.
    fn sign_as_installation(
        &self,
        context: &OrgContext,
        payload: &[u8],
    ) -> Result<OrgSigned, String>;
}

fn room_error(error: MossFfiError) -> ContactAddressError {
    match error {
        MossFfiError::Symbol(_)
        | MossFfiError::Operation {
            code: CONFIG_INVALID,
            ..
        } => ContactAddressError::Unavailable,
        other => ContactAddressError::Failed(other.to_string()),
    }
}

impl MossDmTransport {
    /// Takes a node reference for the room, as an ordinary room does, and
    /// gives it back when entering fails.
    fn enter(
        &self,
        room: &str,
        channels: &[String],
        enter: impl FnOnce(&crate::moss_ffi::MossNode) -> Result<(), MossFfiError>,
    ) -> Result<(), ContactAddressError> {
        let node = self
            .shared_node
            .acquire(0, None)
            .map_err(|error| ContactAddressError::Failed(error.to_string()))?;
        let entered = enter(&node).and_then(|()| {
            channels
                .iter()
                .try_for_each(|channel| node.subscribe_room(room, channel))
        });
        if let Err(error) = entered {
            let _ = node.leave_room(room);
            self.shared_node.release();
            return Err(room_error(error));
        }
        Ok(())
    }
}

impl AnonymousRooms for MossDmTransport {
    fn host(
        &self,
        room: &str,
        seed: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        self.enter(room, channels, |node| node.host_anonymous_room(room, seed))
    }

    fn join(
        &self,
        room: &str,
        host_public: &[u8; 32],
        channels: &[String],
    ) -> Result<(), ContactAddressError> {
        self.enter(room, channels, |node| {
            node.join_anonymous_room(room, host_public)
        })
    }

    fn leave(&self, room: &str, channels: &[String]) {
        if let Ok(node) = self.node() {
            crate::conversation::runtime::close_room(
                &self.shared_node,
                &node,
                room,
                channels,
                "contact address",
            );
        }
    }

    fn sign_as_installation(
        &self,
        context: &OrgContext,
        payload: &[u8],
    ) -> Result<OrgSigned, String> {
        let node = self.node()?;
        let signer = node.identity_signer().map_err(|error| error.to_string())?;
        Ok(org_envelope::sign(signer, context, payload))
    }
}
