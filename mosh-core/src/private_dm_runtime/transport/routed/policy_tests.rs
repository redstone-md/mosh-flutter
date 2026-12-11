use super::*;

fn counterpart(account: &str, trusted: bool) -> Counterpart {
    Counterpart {
        accounts: vec![AccountId::new(account)],
        onion: None,
        trusted,
        ..Default::default()
    }
}

#[test]
fn only_a_trusted_counterpart_gets_the_direct_path_and_only_without_the_toggle() {
    let mut policy = Policy::default();
    policy
        .room_mut("trusted")
        .describe(Party::Counterpart(counterpart("a", true)));
    policy
        .room_mut("stranger")
        .describe(Party::Counterpart(counterpart("b", false)));
    policy.room_mut("undescribed");
    assert_eq!(policy.room_route("trusted", false), Route::Direct);
    assert_eq!(policy.room_route("trusted", true), Route::Tor);
    assert_eq!(policy.room_route("stranger", false), Route::Tor);
    assert_eq!(policy.room_route("undescribed", false), Route::Tor);
    assert_eq!(policy.room_route("unknown", false), Route::Tor);
}

#[test]
fn an_account_takes_the_strictest_route_any_conversation_gives_it() {
    let mut policy = Policy::default();
    policy
        .room_mut("one")
        .describe(Party::Counterpart(counterpart("a", true)));
    policy
        .room_mut("two")
        .describe(Party::Counterpart(counterpart("a", false)));
    let a = AccountId::new("a");
    assert_eq!(policy.account_route(&a, false), Route::Tor);
    policy.remove_room("two");
    assert_eq!(policy.account_route(&a, false), Route::Direct);
    assert_eq!(policy.account_route(&a, true), Route::Tor);
    let own_device = AccountId::new("own");
    policy.own_devices.insert(own_device.clone());
    assert_eq!(policy.account_route(&own_device, true), Route::Direct);
}

// A chat trusted before it knows whom it is with cannot be judged
// against that contact's other chats: it stays on Tor (MOSH-173).
#[test]
fn a_trusted_chat_that_names_no_account_yet_is_reached_over_tor() {
    let mut policy = Policy::default();
    policy
        .room_mut("unnamed")
        .describe(Party::Counterpart(Counterpart {
            trusted: true,
            ..Default::default()
        }));
    assert_eq!(policy.room_route("unnamed", false), Route::Tor);
}

// An account nothing vouches for is a stranger: a frame to it never
// shows the node (MOSH-173 review).
#[test]
fn an_account_no_conversation_names_is_reached_only_over_tor() {
    let mut policy = Policy::default();
    let stranger = AccountId::new("stranger");
    assert_eq!(policy.account_route(&stranger, false), Route::Tor);
    policy.own_devices.insert(stranger.clone());
    assert_eq!(policy.account_route(&stranger, false), Route::Direct);
}

// A contact trusted in one chat and not in another is reached over Tor,
// so the trusted chat's wakes must not show the address either.
#[test]
fn a_trusted_chat_is_tor_only_while_its_contact_s_route_is_tor() {
    let mut policy = Policy::default();
    policy
        .room_mut("trusted")
        .describe(Party::Counterpart(counterpart("a", true)));
    assert!(!policy.tor_only("trusted", false));
    assert!(policy.tor_only("trusted", true));
    policy
        .room_mut("other")
        .describe(Party::Counterpart(counterpart("a", false)));
    assert!(policy.tor_only("trusted", false));
    assert_eq!(policy.room_route("trusted", false), Route::Tor);
}

// A contact's linked device is the contact: a chat that does not trust
// the contact's first device takes the direct path from its second too.
#[test]
fn a_linked_device_of_a_contact_untrusted_elsewhere_is_reached_over_tor() {
    let mut policy = Policy::default();
    let mut both = counterpart("a", true);
    both.accounts.push(AccountId::new("a2"));
    policy
        .room_mut("trusted")
        .describe(Party::Counterpart(both));
    let second = AccountId::new("a2");
    assert_eq!(policy.account_route(&second, false), Route::Direct);

    policy
        .room_mut("other")
        .describe(Party::Counterpart(counterpart("a", false)));
    assert_eq!(policy.account_route(&second, false), Route::Tor);
    assert_eq!(policy.room_route("trusted", false), Route::Tor);
}

#[test]
fn a_room_with_many_members_is_direct_only_while_every_one_is_trusted() {
    let member =
        |account: &str| super::super::super::RoomMember::new(AccountId::new(account), None);
    let mut policy = Policy::default();
    policy
        .room_mut("chat-a")
        .describe(Party::Counterpart(counterpart("a", true)));
    policy
        .room_mut("chat-b")
        .describe(Party::Counterpart(counterpart("b", true)));
    let mut members = RoomMembers {
        members: vec![member("a"), member("b")],
        complete: true,
        moss_room: None,
    };
    policy
        .room_mut("group")
        .describe(Party::Members(members.clone()));
    assert_eq!(policy.room_route("group", false), Route::Direct);
    assert_eq!(policy.room_route("group", true), Route::Tor);

    members.complete = false;
    policy
        .room_mut("group")
        .describe(Party::Members(members.clone()));
    assert_eq!(policy.room_route("group", false), Route::Tor);

    members.complete = true;
    members.members.push(member("stranger"));
    policy.room_mut("group").describe(Party::Members(members));
    assert_eq!(policy.room_route("group", false), Route::Tor);
}

// A phone that waits in the background keeps Tor only while a room needs
// it: one reached over Tor here, or a trusted one whose counterpart was
// not heard on Moss and so may be hiding from us (one-sided trust).
#[test]
fn some_room_needs_tor_until_each_is_trusted_and_heard_directly() {
    let grace = Duration::from_secs(30);
    let start = Instant::now();
    let mut policy = Policy::default();
    policy.room_mut("undescribed");
    assert!(
        !policy.any_needs_tor(false, start, grace),
        "nobody is behind it"
    );

    let trusted = policy.room_mut("trusted");
    trusted.describe(Party::Counterpart(counterpart("a", true)));
    trusted.open = Some(OpenRoom {
        channels: vec!["trusted-chat".into()],
        listen_port: 0,
        static_peer: None,
    });
    assert!(
        !policy.any_needs_tor(false, start, grace),
        "within the grace"
    );
    assert!(policy.any_needs_tor(true, start, grace), "always anonymous");
    assert!(
        policy.any_needs_tor(false, start + grace, grace),
        "silent on Moss: it may reach us only at our onion"
    );
    policy.heard_directly("trusted-chat");
    assert!(!policy.any_needs_tor(false, start + grace, grace));

    policy
        .room_mut("stranger")
        .describe(Party::Counterpart(counterpart("b", false)));
    assert!(policy.any_needs_tor(false, start, grace));
    policy
        .room_mut("stranger")
        .describe(Party::Counterpart(counterpart("b", true)));
    policy.room_mut("stranger").heard_directly = true;
    assert!(!policy.any_needs_tor(false, start + grace, grace));
}
