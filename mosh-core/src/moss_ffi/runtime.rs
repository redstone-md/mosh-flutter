//! Runtime loading and node construction.
use super::*;

impl MossFfiRuntime {
    pub fn load_default() -> Result<Self, MossFfiError> {
        let path = MossDynamicRuntime::from_default_candidates()
            .first_available_path()
            .ok_or_else(|| {
                MossFfiError::Runtime(MossRuntimeError::Load("library not found".into()))
            })?;

        Self::load_from_path(&path)
    }

    pub fn load_from_path(path: &std::path::Path) -> Result<Self, MossFfiError> {
        let library = unsafe { Library::new(path) }
            .map_err(|error| MossFfiError::Runtime(MossRuntimeError::Load(error.to_string())))?;

        Ok(Self {
            init: load_symbol(&library, b"Moss_Init\0")?,
            start: load_symbol(&library, b"Moss_Start\0")?,
            stop: load_symbol(&library, b"Moss_Stop\0")?,
            subscribe: load_symbol(&library, b"Moss_Subscribe\0")?,
            unsubscribe: load_symbol(&library, b"Moss_Unsubscribe\0")?,
            join_room: load_symbol(&library, b"Moss_JoinRoom\0")?,
            leave_room: load_symbol(&library, b"Moss_LeaveRoom\0")?,
            subscribe_room: load_symbol(&library, b"Moss_SubscribeRoom\0")?,
            unsubscribe_room: load_symbol(&library, b"Moss_UnsubscribeRoom\0")?,
            publish_room: load_symbol(&library, b"Moss_PublishRoom\0")?,
            set_room_peer_discovery: try_load_symbol(&library, b"Moss_SetRoomPeerDiscovery\0"),
            host_anonymous_room: try_load_symbol(&library, b"Moss_HostAnonymousRoom\0"),
            join_anonymous_room: try_load_symbol(&library, b"Moss_JoinAnonymousRoom\0"),
            connect: load_symbol(&library, b"Moss_Connect\0")?,
            connect_to_peer: load_symbol(&library, b"Moss_ConnectToPeer\0")?,
            publish: load_symbol(&library, b"Moss_Publish\0")?,
            set_callback: load_symbol(&library, b"Moss_SetCallback\0")?,
            set_event_callback: load_symbol(&library, b"Moss_SetEventCallback\0")?,
            get_mesh_info: load_symbol(&library, b"Moss_GetMeshInfo\0")?,
            get_nat_type: load_symbol(&library, b"Moss_GetNATType\0")?,
            get_public_key: load_symbol(&library, b"Moss_GetPublicKey\0")?,
            free: load_symbol(&library, b"Moss_Free\0")?,
            set_key_store: load_symbol(&library, b"Moss_SetKeyStore\0")?,
            version: try_load_symbol(&library, b"Moss_Version\0"),
            last_error: try_load_symbol(&library, b"Moss_LastError\0"),
            peer_rtt: try_load_symbol(&library, b"Moss_PeerRTT\0"),
            open_stream: try_load_symbol(&library, b"Moss_OpenStream\0"),
            send_stream: try_load_symbol(&library, b"Moss_SendStream\0"),
            on_stream: try_load_symbol(&library, b"Moss_OnStream\0"),
            send_to_peer: try_load_symbol(&library, b"Moss_SendToPeer\0"),
            set_packet_callback: try_load_symbol(&library, b"Moss_SetPacketCallback\0"),
            set_activity_mode: try_load_symbol(&library, b"Moss_SetActivityMode\0"),
            set_onion_relay: try_load_symbol(&library, b"Moss_SetOnionRelay\0"),
            #[cfg(target_os = "android")]
            notify_network_changed: try_load_symbol(&library, b"Moss_NotifyNetworkChanged\0"),
            _library: ManuallyDrop::new(library),
        })
    }

    /// Leaves Moss without a key store, so it generates a key for each node
    /// and keeps none of them.
    fn forget_node_keys(&self) -> Result<(), MossFfiError> {
        check_code("set_key_store", unsafe { (self.set_key_store)(None, None) })
    }

    pub fn init_node(
        self: &Arc<Self>,
        mesh_id: &str,
        config_json: &str,
    ) -> Result<MossNode, MossFfiError> {
        let room = mesh_id.to_string();
        let mesh_id = c_string(mesh_id)?;
        let config = c_string(config_json)?;
        let account_signer = crate::account_key::load_or_create().map_err(|error| {
            crate::diagnostics_log::write(
                crate::diagnostics_log::LogLevel::Error,
                crate::diagnostics_log::kinds::IDENTITY,
                "",
                &format!("account key unavailable: {error}"),
            );
            MossFfiError::IdentityUnavailable
        })?;
        self.forget_node_keys()?;
        let handle = unsafe { (self.init)(mesh_id.as_ptr(), std::ptr::null(), config.as_ptr()) };

        if handle <= 0 {
            return Err(MossFfiError::Operation {
                name: "init",
                code: handle as i32,
            });
        }

        let node = MossNode {
            runtime: Arc::clone(self),
            native: RwLock::new(transport_owner::NativeNode::new(handle)),
            mesh_id: room,
            config_json: config_json.to_string(),
            account_signer,
            addresses: Arc::default(),
        };
        if node.network_id().is_none() {
            return Err(MossFfiError::IdentityUnavailable);
        }
        Ok(node)
    }

    pub fn init_default_node(
        self: &Arc<Self>,
        mesh_id: &str,
        config: &MossNodeConfig,
    ) -> Result<MossNode, MossFfiError> {
        self.init_node(mesh_id, &node_config_json(config))
    }
}
