//! In-person meetings through the contact QR (MOSH-173, ADR 0058): the
//! opener trusts what its camera read; the owner trusts only a scan the user
//! confirmed by comparing the code on both screens.
use super::tests::{installation, joined_chat, requests, service, Installation};
use super::*;
use crate::contact_address::{ContactOpened, Meeting};
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

// The QR people show each other is the contact address. The opener trusts
// what its own camera read. The owner trusts the one-time secret its screen
// showed only once the user saw the opener's screen show the same code and
// confirmed it (MOSH-173): a link opened any other way stays untrusted on
// its side, and so does a QR scan nobody confirmed.
#[test]
fn a_contact_address_read_in_person_makes_a_chat_both_sides_trust() {
    // (what the opener holds, whether its camera read it, owner confirms,
    // owner trusts)
    let cases = [
        (true, true, true, true),
        (true, true, false, false),
        (true, false, true, false),
        (false, true, true, false),
    ];
    for (from_screen, in_person, confirms, owner_trusts) in cases {
        let dir = TempDirectory::new("mosh-contact-in-person");
        let net = MemoryNet::new();
        let mut owner = installation(&net, &dir, 1);
        let mut opener = installation(&net, &dir, 2);
        net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
        let link = if from_screen {
            owner.runtime.contact_address_qr("Аня").unwrap()
        } else {
            owner.runtime.ensure_contact_address("Аня").unwrap()
        };
        let case = format!("{from_screen} {in_person} {confirms}");
        let (opener_chat, owner_chat) = met(&mut owner, &mut opener, &link, in_person, confirms);

        assert_eq!(opener_chat, in_person, "{case}");
        assert_eq!(owner_chat, owner_trusts, "{case}");
    }
}

// Both screens show one code, made from the QR's secret, the request that
// brought it back and a value the owner's device drew once it arrived. The
// scanner learns that value only from the owner's answer, so its screen
// shows no code before then, and a photo holder who saw the code cannot
// make a request with the same one.
#[test]
fn the_owner_s_screen_names_the_scanner_with_the_code_on_the_scanner_s_screen() {
    let dir = TempDirectory::new("mosh-contact-meeting-code");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    assert_eq!(owner.runtime.contact_meeting(&qr), Meeting::Waiting);

    let sent = opener
        .runtime
        .open_contact_address(&qr, "Боря", true)
        .unwrap();
    let ContactOpened::Request(sent) = sent else {
        panic!("a new request")
    };
    assert_eq!(sent.meeting_code, None, "a code before the owner answered");
    service(&mut [&mut owner, &mut opener]);

    let code = requests(&mut opener)[0]
        .meeting_code
        .clone()
        .expect("the scanner shows a code");
    let Meeting::Scanned(scanner) = owner.runtime.contact_meeting(&qr) else {
        panic!("the owner sees the scan")
    };
    assert_eq!((scanner.name.as_str(), scanner.code), ("Боря", code));
}

// Someone photographs the QR and redeems it first. Unconfirmed, the photo
// gains nothing; once the real scanner redeems it too, the QR trusts
// nobody, whatever the user then confirms.
#[test]
fn a_photo_of_the_qr_redeemed_first_gains_no_trust() {
    let dir = TempDirectory::new("mosh-contact-replayed-qr");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let mut photographer = installation(&net, &dir, 3);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    net.link_both(&owner.peer, &photographer.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();

    assert_eq!(
        met(&mut owner, &mut photographer, &qr, true, false),
        (true, false)
    );
    assert!(matches!(
        owner.runtime.contact_meeting(&qr),
        Meeting::Scanned(_)
    ));
    assert_eq!(met(&mut owner, &mut opener, &qr, true, true), (true, false));
    assert_eq!(owner.runtime.contact_meeting(&qr), Meeting::Spoiled);
}

// A second request with the same secret spoils the meeting before the user
// chose: neither scanner is trusted from it.
#[test]
fn a_second_scan_of_one_qr_spoils_its_meeting() {
    let dir = TempDirectory::new("mosh-contact-second-scan");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut first = installation(&net, &dir, 2);
    let mut second = installation(&net, &dir, 3);
    net.link_both(&owner.peer, &first.peer, PeerTransport::Direct);
    net.link_both(&owner.peer, &second.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    for opener in [&mut first, &mut second] {
        let name = opener.peer.clone();
        opener
            .runtime
            .open_contact_address(&qr, &name, true)
            .unwrap();
        service(&mut [&mut owner, &mut *opener]);
    }

    assert_eq!(owner.runtime.contact_meeting(&qr), Meeting::Spoiled);
    assert!(owner.runtime.confirm_contact_meeting(&qr).is_err());
    assert_eq!(met(&mut owner, &mut first, &qr, true, false), (true, false));
    assert_eq!(
        met(&mut owner, &mut second, &qr, true, false),
        (true, false)
    );
}

// The QR's secret dies with its dialog: a scan after it closed, a photo
// say, has nothing to confirm.
#[test]
fn a_closed_qr_meets_nobody() {
    let dir = TempDirectory::new("mosh-contact-closed-qr");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    owner.runtime.end_contact_meeting(&qr);

    assert_eq!(met(&mut owner, &mut opener, &qr, true, true), (true, false));
    assert_eq!(owner.runtime.contact_meeting(&qr), Meeting::Ended);
}

// The user confirms the code and the app stops before the next service
// step: the chat comes back trusted.
#[test]
fn a_confirmed_meeting_stays_trusted_across_a_restart() {
    let dir = TempDirectory::new("mosh-contact-meeting-restart");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    opener
        .runtime
        .open_contact_address(&qr, "Боря", true)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);

    let accepted = owner.runtime.confirm_contact_meeting(&qr).unwrap();
    let mut owner = super::tests::restarted(&net, owner);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    service(&mut [&mut owner, &mut opener]);

    let chat = accepted.chat_session_id.expect("accepted into a chat");
    assert!(owner.runtime.poll_session(&chat).unwrap().trusted);
}

// Someone pasted the link first and then scanned the QR in person: the
// scan still brings the QR's secret to the owner, who can confirm it.
#[test]
fn a_qr_scanned_after_its_link_was_pasted_still_meets() {
    let dir = TempDirectory::new("mosh-contact-pasted-then-scanned");
    let net = MemoryNet::new();
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    net.link_both(&owner.peer, &opener.peer, PeerTransport::Direct);
    let qr = owner.runtime.contact_address_qr("Аня").unwrap();
    let name = opener.peer.clone();
    opener
        .runtime
        .open_contact_address(&qr, &name, false)
        .unwrap();
    service(&mut [&mut owner, &mut opener]);

    assert_eq!(met(&mut owner, &mut opener, &qr, true, true), (true, true));
}

/// The opener opens `link` and the owner takes its request: confirming the
/// meeting of `link` when `confirms` and it is a QR that names this
/// request, else accepting it plainly. Whether each side then trusts the
/// chat, opener first.
fn met(
    owner: &mut Installation,
    opener: &mut Installation,
    link: &str,
    in_person: bool,
    confirms: bool,
) -> (bool, bool) {
    let name = opener.peer.clone();
    opener
        .runtime
        .open_contact_address(link, &name, in_person)
        .unwrap();
    service(&mut [&mut *owner, &mut *opener]);
    let incoming = requests(owner)
        .into_iter()
        .find(|request| request.name == name)
        .expect("the request arrived")
        .request_id;
    let scanned = matches!(
        owner.runtime.contact_meeting(link),
        Meeting::Scanned(scanner) if hex::encode(scanner.request_id) == incoming
    );
    let accepted = match confirms && scanned {
        true => owner.runtime.confirm_contact_meeting(link).unwrap(),
        false => owner.runtime.accept_contact_request(&incoming).unwrap(),
    };
    service(&mut [&mut *owner, &mut *opener]);
    let chat = joined_chat(opener);
    let owner_chat = accepted.chat_session_id.expect("accepted into a chat");
    (
        opener.runtime.poll_session(&chat).unwrap().trusted,
        owner.runtime.poll_session(&owner_chat).unwrap().trusted,
    )
}
