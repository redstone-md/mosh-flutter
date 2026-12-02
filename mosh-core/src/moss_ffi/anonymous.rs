//! Anonymous rooms (Moss `HostAnonymousRoom` / `JoinAnonymousRoom`). Both
//! symbols are optional: an older library has no anonymous rooms, and the
//! caller treats that as "contact address unavailable". These rooms never
//! fall back to `join_room`, which would publish the node's stable id.
use super::transport_owner::Registrations;
use super::*;

/// How this node takes part in an anonymous room, and with which key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnonymousRole {
    /// Listens under the host key derived from this seed.
    Host([u8; 32]),
    /// Reaches hosts whose records verify under this public key.
    Guest([u8; 32]),
}

impl MossNode {
    pub fn anonymous_rooms_supported(&self) -> bool {
        self.runtime.host_anonymous_room.is_some() && self.runtime.join_anonymous_room.is_some()
    }

    pub fn host_anonymous_room(
        &self,
        room: &str,
        host_seed: &[u8; 32],
    ) -> Result<(), MossFfiError> {
        self.anonymous_room(room, AnonymousRole::Host(*host_seed))
    }

    pub fn join_anonymous_room(
        &self,
        room: &str,
        host_public: &[u8; 32],
    ) -> Result<(), MossFfiError> {
        self.anonymous_room(room, AnonymousRole::Guest(*host_public))
    }

    pub(super) fn anonymous_room(
        &self,
        room: &str,
        role: AnonymousRole,
    ) -> Result<(), MossFfiError> {
        let (symbol, name, key, operation) = match role {
            AnonymousRole::Host(seed) => (
                "Moss_HostAnonymousRoom",
                "host_anonymous_room",
                seed,
                self.runtime.host_anonymous_room,
            ),
            AnonymousRole::Guest(public) => (
                "Moss_JoinAnonymousRoom",
                "join_anonymous_room",
                public,
                self.runtime.join_anonymous_room,
            ),
        };
        let operation = operation.ok_or_else(|| MossFfiError::Symbol(symbol.into()))?;
        let room_name = c_string(room)?;
        // SAFETY: the room CString and the 32-byte key outlive the call; a
        // null PSK with length 0 is Moss's documented "no PSK".
        self.register(
            |handle| {
                check_code(name, unsafe {
                    operation(
                        handle,
                        room_name.as_ptr(),
                        std::ptr::null(),
                        0,
                        key.as_ptr(),
                    )
                })
            },
            |registrations: &mut Registrations| {
                registrations.anonymous.insert(room.to_string(), role);
            },
        )
    }
}
