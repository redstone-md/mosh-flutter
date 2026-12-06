//! Two owners with real engines over a memory network: a call whose path is
//! cut past ICE's failure timeout comes back by itself once the path returns.
use super::*;
use crate::native_call::types::Description;
use crate::private_dm_runtime::transport::{memory::MemoryNet, PeerTransport};

struct Side {
    owner: Owner,
    state: State,
    transport: Arc<dyn DmTransport>,
}

impl Side {
    fn new(net: &Arc<MemoryNet>, me: &str, peer: &str, caller: bool) -> Self {
        let transport: Arc<dyn DmTransport> = net.endpoint(me);
        let context = Context {
            session_id: "dm".into(),
            call_id: "call".into(),
            superseded: None,
            active: true,
            caller,
            caller_signer: "caller".into(),
            callee_signer: Some("callee".into()),
            peer: Some(peer.into()),
        };
        let state = State {
            context: Some(context),
            prepared: true,
            ..Default::default()
        };
        Self {
            owner: Owner::new(transport.clone()),
            state,
            transport,
        }
    }

    fn ice(&mut self) -> String {
        let connection = self.owner.connection.as_mut().expect("no connection");
        let snapshot = connection.engine.ask(json!({"action":"snapshot"})).unwrap();
        snapshot["connection"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn ready(&self) -> bool {
        self.state.snapshot.ready
    }
}

/// Steps both owners until `done` holds or `limit` passes, carrying their
/// call signals unless the path is `cut`; true if it held. `done` sees each
/// step's signals before they are carried.
fn run(
    sides: &mut [Side; 2],
    cut: bool,
    limit: Duration,
    mut done: impl FnMut(&mut [Side; 2]) -> bool,
) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        for side in sides.iter_mut() {
            side.owner
                .step(&mut side.state, &*side.transport, None)
                .unwrap();
        }
        assert!(
            sides.iter().all(|side| !side.state.snapshot.failed),
            "the call ended"
        );
        if done(sides) {
            return true;
        }
        let [a, b] = sides;
        carry(a, b, cut);
        carry(b, a, cut);
        // test-policy: wait MOSH-88 -- libwebrtc times ICE consent and failure on its own clock
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Hands `from`'s call signals to `to`, the way the DM session does, or
/// loses them on a cut path.
fn carry(from: &mut Side, to: &mut Side, cut: bool) {
    for (_, _, signal) in from.state.outbound.drain(..) {
        if !cut {
            to.state.inbound.push_back(signal);
        }
    }
}

fn cut(net: &MemoryNet, lost: bool) {
    for (from, to) in [("a", "b"), ("b", "a")] {
        net.drop_frames(from, to, move |_, _| lost);
    }
}

fn both_ready(sides: &mut [Side; 2]) -> bool {
    sides.iter().all(Side::ready)
}

fn caller_ready(sides: &mut [Side; 2]) -> bool {
    sides[0].ready()
}

#[test]
// test-policy: skip MOSH-88 -- needs the built engine through MOSH_MEDIA_ENGINE; CI runs it with --include-ignored
#[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
fn a_call_reconnects_after_its_path_fails_and_returns() {
    let net = MemoryNet::new();
    net.link_both("a", "b", PeerTransport::Direct);
    let mut sides = [
        Side::new(&net, "a", "b", true),
        Side::new(&net, "b", "a", false),
    ];
    assert!(
        run(&mut sides, false, Duration::from_secs(10), both_ready),
        "the call never connected"
    );

    cut(&net, true);
    // The caller restarts in the very step its ICE fails, so its Failed may
    // never be seen from here, but its restart offer is: a description other
    // than the one it repeats while the path is down. Nobody restarts the
    // callee, so it stays Failed.
    let mut offers = Vec::new();
    let failed = |sides: &mut [Side; 2]| {
        for (_, _, signal) in &sides[0].state.outbound {
            if let Signal::Description(offer) = signal {
                if !offers.contains(offer) {
                    offers.push(offer.clone());
                }
            }
        }
        offers.len() > 1 && sides[1].ice() == "Failed"
    };
    assert!(
        run(&mut sides, true, Duration::from_secs(30), failed),
        "ICE never failed and restarted"
    );
    assert!(sides.iter().all(|side| side.state.snapshot.reconnecting));

    // The path returns before the signalling does: the caller's ICE connects
    // alone, as the callee has not heard of the restart and cannot check back.
    cut(&net, false);
    assert!(
        run(&mut sides, true, Duration::from_secs(10), caller_ready),
        "the caller's ICE did not come back; it is {}",
        sides[0].ice()
    );
    assert!(
        run(&mut sides, false, Duration::from_secs(10), both_ready),
        "the call did not reconnect; ICE is {} and {}",
        sides[0].ice(),
        sides[1].ice()
    );
}

#[test]
// test-policy: skip MOSH-88 -- needs the built engine through MOSH_MEDIA_ENGINE; CI runs it with --include-ignored
#[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
fn a_restart_is_answered_while_the_callee_still_has_a_path() {
    let net = MemoryNet::new();
    net.link_both("a", "b", PeerTransport::Direct);
    let mut sides = [
        Side::new(&net, "a", "b", true),
        Side::new(&net, "b", "a", false),
    ];
    assert!(run(&mut sides, false, Duration::from_secs(10), both_ready));

    let [caller, _] = &mut sides;
    let connection = caller.owner.connection.as_mut().unwrap();
    connection.restart_ice(&mut caller.state).unwrap();
    let offer = connection.engine.ask(json!({"action":"restart"})).unwrap();
    // A pending restart hands back its offer; an answered one makes the next.
    let answered = |sides: &mut [Side; 2]| {
        let connection = sides[0].owner.connection.as_mut().unwrap();
        connection.engine.ask(json!({"action":"restart"})).unwrap() != offer
    };
    assert!(
        run(&mut sides, false, Duration::from_secs(5), answered),
        "the callee never answered the restart"
    );
}

/// A description of `side`'s still waiting to be carried, an offer or an answer.
fn described(side: &Side, offer: bool) -> Option<Description> {
    let mut signals = side.state.outbound.iter();
    signals.find_map(|(_, _, signal)| match signal {
        Signal::Description(description) if description.offer == offer => Some(description.clone()),
        _ => None,
    })
}

#[test]
// test-policy: skip MOSH-88 -- needs the built engine through MOSH_MEDIA_ENGINE; CI runs it with --include-ignored
#[ignore = "Requires the real native engine through MOSH_MEDIA_ENGINE"]
fn a_late_copy_of_an_old_answer_leaves_a_newer_restart_unanswered() {
    let net = MemoryNet::new();
    net.link_both("a", "b", PeerTransport::Direct);
    let mut sides = [
        Side::new(&net, "a", "b", true),
        Side::new(&net, "b", "a", false),
    ];
    let mut first = None;
    let connected = |sides: &mut [Side; 2]| {
        first = described(&sides[1], false).or(first.take());
        both_ready(sides)
    };
    assert!(run(&mut sides, false, Duration::from_secs(10), connected));
    let first = first.expect("the callee never answered");

    // One restart is answered in full, so the caller holds a second answer.
    let restart = |side: &mut Side| {
        let connection = side.owner.connection.as_mut().unwrap();
        connection.restart_ice(&mut side.state).unwrap();
    };
    restart(&mut sides[0]);
    let mut steps = 0;
    let answered = |sides: &mut [Side; 2]| {
        let second = described(&sides[1], false).is_some_and(|answer| answer != first);
        steps += usize::from(second || steps > 0);
        steps > 5
    };
    assert!(run(&mut sides, false, Duration::from_secs(5), answered));

    // The next restart's offer is lost, and the first answer comes again.
    restart(&mut sides[0]);
    sides[0].state.outbound.clear();
    sides[0].state.inbound.push_back(Signal::Description(first));
    let repeated = |sides: &mut [Side; 2]| sides[0].ready() && described(&sides[0], true).is_some();
    assert!(
        run(&mut sides, true, Duration::from_secs(4), repeated),
        "the caller stopped repeating its restart offer"
    );
}
