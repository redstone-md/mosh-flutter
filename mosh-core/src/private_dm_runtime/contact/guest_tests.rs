//! Openers of one address share its anonymous room, but each listens only
//! on its own reply channel (ADR 0056).
use super::tests::{installation, open, service};
use crate::contact_address::ContactLink;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::private_dm_runtime::transport::DmTransport;
use crate::test_temp_directory::TempDirectory;

#[test]
fn a_frame_an_owner_device_publishes_on_the_request_channel_reaches_no_opener() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-guests");
    let mut owner = installation(&net, &dir, 1);
    let mut first = installation(&net, &dir, 2);
    let mut second = installation(&net, &dir, 3);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut first, &link, "Боря");
    open(&mut second, &link, "Вера");
    service(&mut [&mut owner, &mut first, &mut second]);
    let route = ContactLink::parse(&link).unwrap().route();
    let request_channel = route.request_channel();
    let _ = net.endpoint(&owner.peer).publish(
        &route.room(),
        &request_channel,
        b"on the request channel",
    );
    for opener in [&first, &second] {
        assert_eq!(
            net.room_frames_received(&opener.peer, &request_channel),
            0,
            "an opener does not listen on the request channel"
        );
    }
}
