//! A message request travels through Tor only (MOSH-177). Each installation
//! runs the routed transport over two memory nets: `direct` stands in for
//! Moss, `tor` for Tor. The contact address is an onion service, so neither
//! side may touch the direct net, before Accept or after.
use super::super::tests::temp_store;
use super::tests::{bodies, joined_chat, open, requests, service, Installation};
use super::*;
use crate::private_dm_runtime::state_tests::connect;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

struct Nets {
    direct: Arc<MemoryNet>,
    tor: Arc<MemoryNet>,
    _dir: TempDirectory,
}

impl Nets {
    fn new(name: &str) -> Self {
        Self {
            direct: MemoryNet::new(),
            tor: MemoryNet::onion_net(),
            _dir: TempDirectory::new(name),
        }
    }

    fn installation(&self, seed: u8) -> Installation {
        let identity = SigningKey::from_bytes(&[seed; 32]);
        let direct = self.direct.authenticated_endpoint(&identity);
        let tor = self.tor.authenticated_endpoint(&identity);
        let peer = direct.local_account().unwrap().into_string();
        let store = Arc::new(
            Persistence::open_with_dek(&self._dir.path().join(format!("store-{seed}")), [seed; 32])
                .unwrap(),
        );
        let transport = RoutedDmTransport::new(direct, tor, AnonymitySettings::new(false));
        let mut runtime =
            PrivateDmRuntime::with_transport(transport, temp_store(), Some(store.clone()));
        runtime.rehydrate();
        Installation::new(runtime, peer, store, seed)
    }

    /// Everything `peer` asked of the direct net: rooms, dials, frames on
    /// any channel and streams.
    fn direct_traffic(&self, peer: &str) -> usize {
        self.direct.all_publish_attempts(peer)
            + self.direct.stream_attempts(peer)
            + self.direct.connect_requests(peer).len()
            + self.direct.rooms_opened(peer).len()
    }
}

#[test]
fn a_stranger_s_request_and_the_chat_it_becomes_never_touch_the_direct_path() {
    let nets = Nets::new("mosh-contact-tor");
    let mut owner = nets.installation(1);
    let mut opener = nets.installation(2);
    nets.direct
        .link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    nets.tor
        .link_both(&owner.peer, &opener.peer, PeerTransport::Direct);

    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    opener
        .runtime
        .send_contact_request_text(&request, "привет".into())
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    let incoming = requests(&mut owner);
    assert_eq!(incoming.len(), 1, "the request reached the owner");
    owner
        .runtime
        .accept_contact_request(&incoming[0].request_id)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    let chat = joined_chat(&mut opener);
    owner.runtime.send_message(&chat, "ответ".into()).unwrap();
    service(&mut [&mut owner, &mut opener]);

    assert!(bodies(&mut owner, &chat)
        .iter()
        .any(|(_, body, _)| body == "привет"));
    assert!(bodies(&mut opener, &chat)
        .iter()
        .any(|(_, body, _)| body == "ответ"));
    for side in [&mut owner, &mut opener] {
        let snapshot = side.runtime.poll_session(&chat).unwrap();
        assert_eq!(snapshot.transport, PeerTransport::Tor);
    }
    assert_eq!(nets.direct_traffic(&owner.peer), 0, "the owner hides");
    assert_eq!(nets.direct_traffic(&opener.peer), 0, "the opener hides");
}

// A chat the owner trusts once the meeting codes matched names its opener
// from the start: without that it could not tell that the opener is the
// contact another chat does not trust, and went on Moss (MOSH-173).
#[test]
fn a_chat_met_in_person_waits_on_tor_while_another_chat_distrusts_its_opener() {
    let nets = Nets::new("mosh-contact-met-sibling");
    let mut owner = nets.installation(1);
    let mut opener = nets.installation(2);
    nets.tor
        .link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let invite = owner
        .runtime
        .create_invite(StartSessionRequest {
            display_name: "Аня".into(),
            listen_port: 0,
            static_peer: None,
        })
        .unwrap();
    // Her service step brings Tor up for the untrusted invitation.
    owner.runtime.poll_session(&invite.session_id).unwrap();
    opener
        .runtime
        .accept_invite(AcceptInviteRequest {
            invite_uri: invite.invite_uri.clone(),
            display_name: "Боря".into(),
            listen_port: 0,
            static_peer: None,
            in_person: false,
        })
        .unwrap();
    connect(&mut owner.runtime, &mut opener.runtime, &invite.session_id);

    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    opener
        .runtime
        .open_contact_address(&qr, "Боря", true)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);
    let met = owner.runtime.confirm_contact_meeting(&qr).unwrap();
    service(&mut [&mut owner, &mut opener]);

    let chat = met.chat_session_id.expect("accepted into a chat");
    assert!(owner.runtime.poll_session(&chat).unwrap().trusted);
    assert_eq!(nets.direct_traffic(&owner.peer), 0, "the owner hides");
}
