//! The limits on what an owner device stores and opens (ADR 0056,
//! "Limits"), on the memory network with the service step's clock driven
//! through `drain_inbound_at`. Each overflow has a control that still works.
use super::tests::{bodies, installation, open, requests, Installation};
use super::*;
use crate::contact_address::{
    proof_context, proof_payload, reply_key_pair, seal_opener, AddressKeys, ContactLink,
    OpenerFrame, RequestIntro,
};
use crate::private_dm_runtime::transport::memory::{MemoryNet, MemoryTransport};
use crate::private_dm_runtime::transport::ContactRoutes;
use crate::test_temp_directory::TempDirectory;
use ed25519_dalek::SigningKey;

/// A few service rounds of every installation at the instant `now`.
pub(super) fn step(installations: &mut [&mut Installation], now: u64) {
    for _ in 0..6 {
        for installation in installations.iter_mut() {
            installation.runtime.drain_inbound_at(now);
        }
    }
}

/// `friend` asks through `link` and `owner` accepts at `now`; returns the
/// chat they share.
pub(super) fn accepted_chat(
    net: &MemoryNet,
    owner: &mut Installation,
    friend: &mut Installation,
    link: &str,
    now: u64,
) -> String {
    net.link_both(&owner.peer, &friend.peer, PeerTransport::Direct);
    open(friend, link, "Боря");
    step(&mut [&mut *owner, &mut *friend], now);
    let incoming = requests(owner)[0].request_id.clone();
    owner.runtime.accept_contact_request(&incoming).unwrap();
    step(&mut [&mut *owner, &mut *friend], now);
    owner.runtime.list_sessions().unwrap().sessions[0]
        .session_id
        .clone()
}

pub(super) fn names(owner: &mut Installation) -> Vec<String> {
    requests(owner)
        .into_iter()
        .map(|request| request.name)
        .collect()
}

#[test]
fn a_text_to_an_address_nothing_can_be_sealed_to_is_not_called_too_long() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-unsealable");
    let mut opener = installation(&net, &dir, 2);
    let keys = AddressKeys::derive(&[9; 32]);
    let link = ContactLink::render_sealed_to(&keys, [0; 32], "Аня", &["owner".into()]).unwrap();
    let request = open(&mut opener, &link, "Боря");
    let error = opener
        .runtime
        .send_contact_request_text(&request, "Привет".into())
        .unwrap_err();
    assert!(matches!(error, ContactAddressError::Failed(_)), "{error:?}");
}

/// An opener built by hand: it sends what an honest client refuses to, such
/// as a flood of requests, too many texts or oversized frames, under a Moss
/// id of its own.
pub(super) struct Forged {
    endpoint: Arc<MemoryTransport>,
    address: ContactLink,
    pub intro: RequestIntro,
    request_seed: [u8; 32],
}

impl Forged {
    /// A guest on `link`'s route whose Moss identity derives from `seed`,
    /// introduced as `name`.
    pub fn new(net: &Arc<MemoryNet>, link: &str, seed: u8, name: &str) -> Self {
        let endpoint = net.authenticated_endpoint(&SigningKey::from_bytes(&[seed; 32]));
        let address = ContactLink::parse(link).unwrap();
        let route = address.route();
        endpoint.join(&route.room(), &address.hosts, &[]).unwrap();
        Self::asking(endpoint, address, seed, name)
    }

    /// The same opener asking again under a new request id, as after it
    /// withdrew this request.
    pub fn reask(&self) -> Self {
        let seed = self.intro.request_id[0].wrapping_add(128);
        Self::asking(
            self.endpoint.clone(),
            self.address.clone(),
            seed,
            &self.intro.name,
        )
    }

    fn asking(endpoint: Arc<MemoryTransport>, address: ContactLink, seed: u8, name: &str) -> Self {
        let request_id = [seed; 16];
        let (_, reply_key) = reply_key_pair(&[seed; 32]);
        let request_seed = [seed.wrapping_add(1); 32];
        let request_key = SigningKey::from_bytes(&request_seed)
            .verifying_key()
            .to_bytes();
        let payload = proof_payload(
            &address.address_key,
            &request_id,
            &reply_key,
            &request_key,
            name,
        );
        let proof = endpoint
            .sign_as_installation(&proof_context(&address.route().room()), &payload)
            .unwrap()
            .sig;
        let intro = RequestIntro {
            request_id,
            opener: endpoint.local_account().unwrap(),
            name: name.into(),
            reply_key,
            request_key,
            proof,
            met: None,
        };
        Self {
            endpoint,
            address,
            intro,
            request_seed,
        }
    }

    /// Sends the request frame.
    pub fn ask(&self) {
        self.send(&OpenerFrame::Request(self.intro.clone()));
    }

    /// Sends one text of this request.
    pub fn write(&self, message_id: &str, body: &str) {
        self.send(&OpenerFrame::Text {
            request_id: self.intro.request_id,
            text: RequestText {
                message_id: message_id.into(),
                body: body.into(),
                sent_at_ms: 1,
            },
        });
    }

    fn send(&self, frame: &OpenerFrame) {
        let sealed = seal_opener(
            frame,
            &SigningKey::from_bytes(&self.request_seed),
            &self.address.address_key,
            &self.address.seal_key,
        )
        .unwrap();
        let route = self.address.route();
        self.endpoint
            .publish(&route.room(), &route.request_channel(), &sealed)
            .unwrap();
    }

    /// How many answers `owner` sent this request: acknowledgements, and
    /// invitations once accepted.
    pub fn answers(&self, net: &MemoryNet, owner: &Installation) -> usize {
        let channel = self.address.route().reply_channel(&self.intro.request_id);
        net.publish_attempts(&owner.peer, &channel)
    }
}

/// Every opener in `openers` sends its request, then the owner takes a step
/// at `now`; returns how many requests the owner holds.
fn flood(owner: &mut Installation, openers: &[Forged], now: u64) -> usize {
    for opener in openers {
        opener.ask();
    }
    step(&mut [owner], now);
    requests(owner).len()
}

#[test]
fn new_requests_are_stored_five_at_once_then_one_a_minute() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-bucket");
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let openers: Vec<Forged> = (0..7)
        .map(|index| Forged::new(&net, &link, 100 + index, &format!("Гость {index}")))
        .collect();
    let start = now_ms();
    assert_eq!(flood(&mut owner, &openers, start), 5);
    openers[0].write("m1", "Привет");
    assert_eq!(flood(&mut owner, &openers, start + 59_000), 5);
    assert_eq!(
        openers[5].answers(&net, &owner),
        0,
        "dropped unacknowledged"
    );
    assert_eq!(
        requests(&mut owner)[0].messages[0].body,
        "Привет",
        "a stored request keeps taking texts while the bucket is empty"
    );

    assert_eq!(flood(&mut owner, &openers, start + 60_000), 6);
    assert_eq!(flood(&mut owner, &openers, start + 120_000), 7);
    assert_eq!(openers[6].answers(&net, &owner), 1);
}

#[test]
fn a_frame_over_4_kib_is_dropped() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-frame-size");
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let oversized = Forged::new(&net, &link, 100, &"ж".repeat(2_100));
    let fitting = Forged::new(&net, &link, 101, "Вера");
    flood(&mut owner, &[oversized, fitting], now_ms());
    assert_eq!(names(&mut owner), ["Вера"]);
}

#[test]
fn a_request_keeps_10_texts_of_at_most_2000_bytes() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-text-limits");
    let mut owner = installation(&net, &dir, 1);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let opener = Forged::new(&net, &link, 100, "Боря");
    opener.ask();
    opener.write("long", &"a".repeat(2_001));
    for index in 0..11 {
        opener.write(&format!("m{index}"), &"ж".repeat(1_000));
    }
    let now = now_ms();
    step(&mut [&mut owner], now);
    let texts: Vec<String> = requests(&mut owner)[0]
        .messages
        .iter()
        .map(|message| message.message_id.clone())
        .collect();
    let first_ten: Vec<String> = (0..10).map(|index| format!("m{index}")).collect();
    assert_eq!(texts, first_ten);
    assert_eq!(
        opener.answers(&net, &owner),
        11,
        "the rest go unacknowledged"
    );

    opener.write("m3", &"ж".repeat(1_000));
    step(&mut [&mut owner], now);
    assert_eq!(
        opener.answers(&net, &owner),
        12,
        "a repeat of a stored text is still acknowledged"
    );
}

#[test]
fn the_opener_cannot_write_past_the_request_limits() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-opener-limits");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let request = open(&mut opener, &link, "Боря");
    let mut write = |body: String| opener.runtime.send_contact_request_text(&request, body);
    assert_eq!(
        write("a".repeat(2_001)),
        Err(ContactAddressError::TextLimit)
    );
    assert_eq!(
        write("\n".repeat(2_000)),
        Err(ContactAddressError::TextLimit),
        "escaped, it does not fit in one frame"
    );
    for _ in 0..10 {
        write("ж".repeat(1_000)).unwrap();
    }
    assert_eq!(write("ещё".into()), Err(ContactAddressError::TextLimit));

    // Each write re-sent every unacknowledged frame, more than one step
    // opens; the repeats bring the rest.
    let start = now_ms();
    for second in 0..5 {
        step(&mut [&mut owner, &mut opener], start + second * 1_000);
    }
    assert_eq!(requests(&mut owner)[0].messages.len(), 10);
}

#[test]
fn a_step_opens_32_frames_and_the_owners_chat_still_gets_its_message() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-step-budget");
    let mut owner = installation(&net, &dir, 1);
    let mut friend = installation(&net, &dir, 2);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    let now = now_ms();
    let chat = accepted_chat(&net, &mut owner, &mut friend, &link, now);
    let opener = Forged::new(&net, &link, 100, "Гость");
    opener.ask();
    step(&mut [&mut owner], now);
    let before = opener.answers(&net, &owner);

    for _ in 0..40 {
        opener.ask();
    }
    friend.runtime.send_message(&chat, "Привет".into()).unwrap();
    owner.runtime.drain_inbound_at(now);
    assert_eq!(opener.answers(&net, &owner) - before, 32);
    step(&mut [&mut owner], now);
    assert_eq!(
        opener.answers(&net, &owner) - before,
        32,
        "the rest are dropped"
    );
    assert!(bodies(&mut owner, &chat)
        .iter()
        .any(|(_, body, _)| body == "Привет"));
}
