//! Openers of one address share its anonymous room but hear nothing of
//! each other (ADR 0056).
use super::tests::{installation, open, service};
use crate::contact_address::ContactLink;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

#[test]
fn an_opener_never_receives_another_openers_request() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-guests");
    let mut owner = installation(&net, &dir, 1);
    let mut first = installation(&net, &dir, 2);
    let mut second = installation(&net, &dir, 3);
    let link = owner.runtime.ensure_contact_address("Аня").unwrap();
    open(&mut first, &link, "Боря");
    open(&mut second, &link, "Вера");
    service(&mut [&mut owner, &mut first, &mut second]);
    let request_channel = ContactLink::parse(&link).unwrap().route().request_channel();
    assert!(net.room_frames_received(&owner.peer, &request_channel) >= 2);
    for opener in [&first, &second] {
        assert_eq!(
            net.room_frames_received(&opener.peer, &request_channel),
            0,
            "an opener hears no other opener's request"
        );
    }
}
