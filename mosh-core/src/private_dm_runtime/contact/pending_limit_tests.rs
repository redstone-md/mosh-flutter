//! The pending limits (ADR 0056, "Limits"): 50 undecided requests per
//! account without eviction, and one per opener Moss id and address. The
//! requests and chats already there keep working.
use super::limit_tests::{accepted_chat, names, step, Forged};
use super::tests::{bodies, installation, open, requests, Installation};
use super::*;
use crate::contact_address::ContactRequestStatus;
use crate::private_dm_runtime::transport::memory::MemoryNet;
use crate::test_temp_directory::TempDirectory;

const MINUTE_MS: u64 = 60_000;

/// `waiting`'s request and 49 forged ones bring `owner` to 50 pending
/// requests, one a minute from `start` to stay within the bucket. Returns
/// the request id of `waiting`, the forged openers and the clock.
fn fill(
    net: &Arc<MemoryNet>,
    owner: &mut Installation,
    waiting: &mut Installation,
    start: u64,
) -> (String, Vec<Forged>, u64) {
    net.link_both(&owner.peer, &waiting.peer, PeerTransport::Direct);
    let link = owner.runtime.contact_address("Аня").unwrap();
    let pending = open(waiting, &link, "Вера");
    step(&mut [&mut *owner, &mut *waiting], start);
    let flood: Vec<Forged> = (0..49)
        .map(|index| Forged::new(net, &link, 100 + index, &format!("Гость {index}")))
        .collect();
    let mut now = start;
    for opener in &flood {
        now += MINUTE_MS;
        opener.ask();
        step(&mut [&mut *owner], now);
    }
    assert_eq!(requests(owner).len(), 50);
    (pending, flood, now)
}

#[test]
fn past_50_pending_requests_a_new_one_waits_until_the_owner_decides() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-pending-cap");
    let mut owner = installation(&net, &dir, 1);
    let mut waiting = installation(&net, &dir, 2);
    let (_, flood, now) = fill(&net, &mut owner, &mut waiting, now_ms());
    let link = owner.runtime.contact_address("Аня").unwrap();
    let late = Forged::new(&net, &link, 200, "Поздний");
    late.ask();
    step(&mut [&mut owner], now + MINUTE_MS);
    assert_eq!(requests(&mut owner).len(), 50, "nothing is evicted");
    assert!(!names(&mut owner).contains(&late.intro.name));
    assert_eq!(
        late.answers(&net, &owner),
        0,
        "neither stored nor acknowledged"
    );

    let first = hex::encode(flood[0].intro.request_id);
    owner.runtime.delete_contact_request(&first).unwrap();
    late.ask();
    step(&mut [&mut owner], now + 2 * MINUTE_MS);
    assert!(names(&mut owner).contains(&late.intro.name));
    assert_eq!(late.answers(&net, &owner), 1);
}

#[test]
fn at_50_pending_requests_the_ones_already_there_and_the_chats_keep_working() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-pending-cap-controls");
    let mut owner = installation(&net, &dir, 1);
    let mut friend = installation(&net, &dir, 2);
    let mut waiting = installation(&net, &dir, 3);
    let link = owner.runtime.contact_address("Аня").unwrap();
    let start = now_ms();
    let chat = accepted_chat(&net, &mut owner, &mut friend, &link, start);
    let (pending, _, now) = fill(&net, &mut owner, &mut waiting, start);

    waiting
        .runtime
        .send_contact_request_text(&pending, "Ещё вопрос".into())
        .unwrap();
    friend
        .runtime
        .send_message(&chat, "Как дела?".into())
        .unwrap();
    step(&mut [&mut owner, &mut waiting, &mut friend], now);
    let held = requests(&mut owner)
        .into_iter()
        .find(|request| request.request_id == pending)
        .unwrap();
    assert_eq!(held.messages[0].body, "Ещё вопрос");
    assert!(bodies(&mut owner, &chat)
        .iter()
        .any(|(_, body, _)| body == "Как дела?"));

    owner.runtime.accept_contact_request(&pending).unwrap();
    step(&mut [&mut owner, &mut waiting], now);
    assert_eq!(waiting.runtime.list_sessions().unwrap().sessions.len(), 1);
}

#[test]
fn an_opener_has_one_undecided_request_per_address() {
    let net = MemoryNet::new();
    let dir = TempDirectory::new("mosh-contact-one-per-opener");
    let mut owner = installation(&net, &dir, 1);
    let mut opener = installation(&net, &dir, 2);
    let link = owner.runtime.contact_address("Аня").unwrap();
    let first = open(&mut opener, &link, "Боря");
    let start = now_ms();
    step(&mut [&mut owner, &mut opener], start);
    opener.runtime.delete_contact_request(&first).unwrap();
    let second = open(&mut opener, &link, "Боря");
    let other = Forged::new(&net, &link, 100, "Вера");
    other.ask();

    step(&mut [&mut owner, &mut opener], start + MINUTE_MS);
    let held: Vec<String> = requests(&mut owner)
        .into_iter()
        .map(|request| request.request_id)
        .collect();
    assert_eq!(held.len(), 2, "another opener is still served");
    assert!(held.contains(&first) && !held.contains(&second));
    assert_eq!(
        requests(&mut opener)[0].status,
        ContactRequestStatus::Sending
    );

    owner.runtime.delete_contact_request(&first).unwrap();
    step(&mut [&mut owner, &mut opener], start + 3 * MINUTE_MS);
    assert!(requests(&mut owner)
        .iter()
        .any(|request| request.request_id == second));
}
