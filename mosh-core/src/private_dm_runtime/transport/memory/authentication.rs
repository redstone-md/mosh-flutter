use super::*;

impl MemoryNet {
    /// Use real identity signatures while retaining transport fault controls.
    pub fn authenticated_endpoint(
        self: &Arc<Self>,
        identity: &ed25519_dalek::SigningKey,
    ) -> Arc<MemoryTransport> {
        let peer = crate::account_id::AccountId::of_signer(identity).into_string();
        let mut endpoint = self.endpoint(&peer);
        Arc::get_mut(&mut endpoint).unwrap().identity = Some(identity.clone());
        endpoint
    }
}
