//! An onion route that a relay took and then carries nothing on (MOSH-191):
//! the side that hears nothing renews its rendezvous, the other waits for
//! it to move, and a quiet call that still carries packets is left alone.
use super::*;
use crate::private_dm_runtime::transport::call_path::paths::ANNOUNCE_EVERY;
use crate::private_dm_runtime::transport::call_path::watch::{FIRST_PACKET_WITHIN, SILENT_AFTER};
use crate::private_dm_runtime::transport::call_path::ROUTE_TIMEOUT;

#[path = "silent_budget_tests.rs"]
mod silent_budget_tests;

pub(super) const TICK: Duration = Duration::from_millis(500);
/// How much later than this side's the other side's route may open: Moss
/// waits up to 15 s to confirm one.
const PEER_ROUTE_LATER: Duration = Duration::from_secs(15);

impl Call {
    /// One tick of a call whose media sends when `sends`: both sides take
    /// what arrived, send, and tell each other what their paths need, the
    /// signals crossing in flight as they do over Tor, minus those `lost`
    /// picks. Answers how many packets alice and bob received.
    pub(super) fn tick(
        &self,
        sends: bool,
        lost: &mut dyn FnMut(&PathSignal) -> bool,
    ) -> [usize; 2] {
        let received = [Call::received(&self.alice), Call::received(&self.bob)];
        if sends {
            let _ = (Call::send(&self.alice), Call::send(&self.bob));
        }
        for _ in 0..6 {
            let told = [&self.alice, &self.bob].map(|side| Call::paths(side).step_call(&side.peer));
            for (to, signals) in [(&self.bob, &told[0]), (&self.alice, &told[1])] {
                for signal in signals.iter().filter(|signal| !lost(signal)) {
                    Call::paths(to).receive_call(&to.peer, signal.clone());
                }
            }
        }
        self.wait(TICK);
        received
    }

    /// Both sides send a packet every tick for `time`; answers how many
    /// packets alice and bob received.
    pub(super) fn talk(&self, time: Duration) -> [usize; 2] {
        self.talk_losing(time, |_| false)
    }

    /// [`Self::talk`] on a net that loses the path signals `lost` picks.
    fn talk_losing(&self, time: Duration, mut lost: impl FnMut(&PathSignal) -> bool) -> [usize; 2] {
        let ticks = time.as_millis() / TICK.as_millis();
        (0..ticks).fold([0, 0], |[alice, bob], _| {
            let [a, b] = self.tick(true, &mut lost);
            [alice + a, bob + b]
        })
    }

    /// A call between strangers on a net of `relays` relays, its path open
    /// and carrying media.
    pub(super) fn talking(relays: usize) -> Self {
        let operators: Vec<String> = (0..relays).map(|n| format!("op-{n}")).collect();
        let operators: Vec<&str> = operators.iter().map(String::as_str).collect();
        let call = Call::build(false, false, &operators, false);
        let [alice, bob] = call.talk(TICK * 6);
        assert!(alice > 0 && bob > 0, "the path carries media first");
        call
    }
}

// Both ends of the call wait at relays, and bob's drops what crosses it:
// neither side hears the other, so each renews its rendezvous.
#[test]
fn a_relay_that_drops_both_ways_is_left_for_a_new_path() {
    let call = Call::talking(3);
    let silent = call.net.rendezvous_relay(BOB).unwrap();
    call.net.silence_onion_relay(&silent, true);

    call.talk(SILENT_AFTER + TICK * 2);

    let [alice, bob] = call.talk(TICK * 4);
    assert!(alice > 0 && bob > 0, "media flows again: {alice} and {bob}");
    for side in [ALICE, BOB] {
        assert_ne!(call.net.rendezvous_relay(side), Some(silent.clone()));
    }
}

// Only what reaches alice is dropped, at the relay she waits at. Bob keeps
// hearing her and keeps his rendezvous; he routes to her new one.
#[test]
fn only_the_side_that_hears_nothing_renews_its_rendezvous() {
    let call = Call::talking(3);
    let alice_relay = call.net.rendezvous_relay(ALICE);
    let bob_relay = call.net.rendezvous_relay(BOB);
    let opened = call.net.rendezvous_opened();
    call.net
        .deafen_onion_relay(alice_relay.as_deref().unwrap(), true);

    let [_, bob] = call.talk(SILENT_AFTER + TICK * 2);
    let [alice, _] = call.talk(TICK * 4);

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_ne!(call.net.rendezvous_relay(ALICE), alice_relay);
    assert_eq!(call.net.rendezvous_relay(BOB), bob_relay);
    assert_eq!(call.net.rendezvous_opened(), opened + 1);
}

// Alice's new rendezvous reaches bob only late, while she still hears
// nothing; she waits for him rather than renewing again.
#[test]
fn a_renewed_rendezvous_waits_for_the_peer_to_route_there() {
    let call = Call::talking(3);
    let deaf = call.net.rendezvous_relay(ALICE).unwrap();
    call.net.deafen_onion_relay(&deaf, true);
    let opened = call.net.rendezvous_opened();
    let net = Arc::clone(&call.net);
    let alice_s = move |signal: &PathSignal| match signal {
        PathSignal::Onion(address) => {
            net.rendezvous_relay(ALICE).as_deref() == Some(address.relay())
        }
        _ => false,
    };

    call.talk_losing(SILENT_AFTER + TICK * 2, alice_s.clone());
    assert_eq!(call.net.rendezvous_opened(), opened + 1, "alice renewed");
    call.talk_losing(FIRST_PACKET_WITHIN - ANNOUNCE_EVERY - TICK * 2, alice_s);
    let [alice, bob] = call.talk(ANNOUNCE_EVERY + TICK * 2);

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_eq!(call.net.rendezvous_opened(), opened + 1, "and only once");
}

// Bob turns his route to alice's new rendezvous and from then on hears her
// only once her route moves there too, which takes her a lost probe and a
// slow try. He waits for her rather than renewing his own.
#[test]
fn a_side_that_turned_to_the_peer_s_new_rendezvous_waits_for_its_route() {
    let call = Call::talking(3);
    let bob_relay = call.net.rendezvous_relay(BOB);
    let opened = call.net.rendezvous_opened();
    call.net.confirm_onion_routes_in(ROUTE_TIMEOUT);
    call.net.lose_next_probe(ALICE);
    let alice_relay = call.net.rendezvous_relay(ALICE).unwrap();
    call.net.deafen_onion_relay(&alice_relay, true);

    call.talk(Duration::from_secs(60));
    let [alice, bob] = call.talk(TICK * 4);

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_eq!(
        call.net.rendezvous_opened(),
        opened + 1,
        "only alice renewed"
    );
    assert_eq!(call.net.rendezvous_relay(BOB), bob_relay);
}

// With microphone and camera off only ICE's checks and RTCP cross the
// route; the callee's checks come every 2.5 s, and with jitter and a lost
// one now and then that is no silence.
#[test]
fn a_quiet_call_that_still_carries_packets_keeps_its_path() {
    let call = Call::talking(3);
    let opened = call.net.rendezvous_opened();
    let gaps = [3, 6, 5, 11];

    let mut received = [0, 0];
    for ticks in gaps.iter().cycle().take(24) {
        for tick in 0..*ticks {
            let [a, b] = call.tick(tick == 0, &mut |_| false);
            received = [received[0] + a, received[1] + b];
        }
    }

    assert!(received.iter().all(|&count| count >= 20), "{received:?}");
    assert_eq!(call.net.rendezvous_opened(), opened);
    assert_eq!(Call::route(&call.alice).kind, CallRouteKind::Onion);
}

// Alice's route is open while bob's still opens, so nothing can come from
// him yet; she waits for his first packet.
#[test]
fn a_peer_that_opens_its_route_late_is_waited_for() {
    let call = Call::strangers();
    // Bob's rendezvous reaches alice; hers does not reach him yet.
    let step = |from: &Side, to: &Side, delivered: bool| {
        for signal in Call::paths(from).step_call(&from.peer) {
            if delivered {
                Call::paths(to).receive_call(&to.peer, signal);
            }
        }
    };
    step(&call.bob, &call.alice, true);
    step(&call.bob, &call.alice, true);
    step(&call.alice, &call.bob, false);
    step(&call.alice, &call.bob, false);
    Call::send(&call.alice).expect("alice's route is open");
    let opened = call.net.rendezvous_opened();

    let mut waited = Duration::ZERO;
    while waited < PEER_ROUTE_LATER {
        let _ = Call::send(&call.alice);
        assert_eq!(Call::received(&call.alice), 0);
        step(&call.alice, &call.bob, false);
        call.wait(TICK);
        waited += TICK;
    }
    let [alice, bob] = call.talk(TICK * 6);

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_eq!(call.net.rendezvous_opened(), opened);
}

// The route opens while offer and answer still cross Tor, so no media
// flows either way yet; nothing is expected until this side sends.
#[test]
fn a_route_waiting_for_the_call_s_media_is_not_silent() {
    let call = Call::strangers();
    call.settle();
    let opened = call.net.rendezvous_opened();

    for _ in 0..(FIRST_PACKET_WITHIN * 2).as_millis() / TICK.as_millis() {
        call.tick(false, &mut |_| false);
    }
    let [alice, bob] = call.talk(TICK * 4);

    assert!(alice > 0 && bob > 0, "{alice} and {bob}");
    assert_eq!(call.net.rendezvous_opened(), opened);
}
