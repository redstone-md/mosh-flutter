//! Which calls keep this user's devices busy, decided on a given clock.
use super::*;

const NOW: u64 = 1_000_000;

fn ids(calls: &[&str]) -> BTreeSet<String> {
    calls.iter().map(|call| call.to_string()).collect()
}

/// `device` holds `call`, placed by `caller` with no receiver chosen.
fn occupied(device: &str, call: &str, caller: &str) -> CallOccupancy {
    let mut occupancy = CallOccupancy::default();
    occupancy.reserve(device, call, caller, None, NOW);
    occupancy
}

mod reserve {
    use super::*;

    #[test]
    fn a_reservation_just_inside_its_lease() {
        let occupancy = occupied("phone", "call", "caller");
        assert_eq!(occupancy.calls(NOW + LEASE_MS - 1), ids(&["call"]));
    }

    #[test]
    fn a_reservation_at_the_end_of_its_lease() {
        let occupancy = occupied("phone", "call", "caller");
        assert_eq!(occupancy.calls(NOW + LEASE_MS), ids(&[]));
    }

    #[test]
    fn a_device_moving_to_another_call() {
        let mut occupancy = occupied("phone", "old", "caller");
        occupancy.reserve("phone", "new", "caller", None, NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["new"]));
    }

    #[test]
    fn a_65th_device() {
        let mut occupancy = CallOccupancy::default();
        for device in 0..64 {
            occupancy.reserve(&format!("device-{device}"), "held", "caller", None, NOW);
        }
        occupancy.reserve("device-64", "refused", "caller", None, NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["held"]));
    }

    #[test]
    fn one_of_64_devices_moving_to_another_call() {
        let mut occupancy = CallOccupancy::default();
        for device in 0..64 {
            occupancy.reserve(&format!("device-{device}"), "held", "caller", None, NOW);
        }
        occupancy.reserve("device-0", "moved", "caller", None, NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["held", "moved"]));
    }

    #[test]
    fn a_65th_device_once_the_others_expired() {
        let mut occupancy = CallOccupancy::default();
        for device in 0..64 {
            occupancy.reserve(&format!("device-{device}"), "held", "caller", None, NOW);
        }
        occupancy.reserve("device-64", "later", "caller", None, NOW + LEASE_MS);
        assert_eq!(occupancy.calls(NOW + LEASE_MS), ids(&["later"]));
    }
}

mod reserve_selected {
    use super::*;

    #[test]
    fn no_admitted_offer() {
        let mut occupancy = CallOccupancy::default();
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&[]));
    }

    #[test]
    fn the_admitted_offer_from_its_caller() {
        let mut occupancy = CallOccupancy::default();
        occupancy.admit_offer("call", "caller");
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["call"]));
    }

    #[test]
    fn the_admitted_offer_from_another_caller() {
        let mut occupancy = CallOccupancy::default();
        occupancy.admit_offer("call", "caller");
        occupancy.reserve_selected("sibling", "call", "impostor", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&[]));
    }

    #[test]
    fn another_call_from_the_admitted_caller() {
        let mut occupancy = CallOccupancy::default();
        occupancy.admit_offer("call", "caller");
        occupancy.reserve_selected("sibling", "invented", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&[]));
    }

    #[test]
    fn a_device_already_holding_another_call() {
        let mut occupancy = occupied("sibling", "other", "caller");
        occupancy.admit_offer("call", "caller");
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["other"]));
    }

    #[test]
    fn a_device_whose_other_call_expired() {
        let mut occupancy = occupied("sibling", "other", "caller");
        occupancy.admit_offer("call", "caller");
        occupancy.reserve_selected("sibling", "call", "caller", NOW + LEASE_MS);
        assert_eq!(occupancy.calls(NOW + LEASE_MS), ids(&["call"]));
    }
}

mod permits_end {
    use super::*;

    fn selected() -> CallOccupancy {
        let mut occupancy = CallOccupancy::default();
        occupancy.reserve("phone", "call", "caller", Some("sibling".into()), NOW);
        occupancy
    }

    #[test]
    fn a_call_nobody_reserved() {
        assert_eq!(selected().permits_end("caller", "other"), None);
    }

    #[test]
    fn its_caller() {
        assert_eq!(selected().permits_end("caller", "call"), Some(true));
    }

    #[test]
    fn its_selected_receiver() {
        assert_eq!(selected().permits_end("sibling", "call"), Some(true));
    }

    #[test]
    fn a_device_outside_the_call() {
        assert_eq!(selected().permits_end("phone", "call"), Some(false));
    }
}

mod release {
    use super::*;

    #[test]
    fn the_call_the_device_holds() {
        let mut occupancy = occupied("phone", "call", "caller");
        occupancy.release("phone", "call");
        assert_eq!(occupancy.calls(NOW), ids(&[]));
    }

    #[test]
    fn a_call_the_device_no_longer_holds() {
        let mut occupancy = occupied("phone", "new", "caller");
        occupancy.release("phone", "old");
        assert_eq!(occupancy.calls(NOW), ids(&["new"]));
    }
}

mod finish {
    use super::*;

    /// After `finish`, whether the admitted offer still lets its caller
    /// select a device.
    fn selectable_after(confirmed: bool) -> BTreeSet<String> {
        let mut occupancy = occupied("phone", "call", "caller");
        occupancy.reserve("tablet", "call", "caller", None, NOW);
        occupancy.reserve("laptop", "other", "caller", None, NOW);
        occupancy.admit_offer("call", "caller");
        occupancy.finish("call", confirmed);
        assert_eq!(occupancy.calls(NOW), ids(&["other"]));
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        occupancy.calls(NOW)
    }

    #[test]
    fn a_confirmed_end() {
        assert_eq!(selectable_after(true), ids(&["other"]));
    }

    #[test]
    fn an_unconfirmed_end() {
        assert_eq!(selectable_after(false), ids(&["call", "other"]));
    }
}

mod receive_end {
    use super::*;

    #[test]
    fn from_the_caller() {
        let mut occupancy = occupied("phone", "call", "caller");
        occupancy.reserve("laptop", "call", "other-caller", None, NOW);
        occupancy.receive_end("caller", "call");
        assert_eq!(occupancy.permits_end("caller", "call"), Some(false));
    }

    #[test]
    fn from_the_caller_of_the_admitted_offer() {
        let mut occupancy = CallOccupancy::default();
        occupancy.admit_offer("call", "caller");
        occupancy.receive_end("caller", "call");
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&[]));
    }

    #[test]
    fn from_the_selected_receiver() {
        let mut occupancy = CallOccupancy::default();
        occupancy.reserve("tablet", "call", "caller", Some("sibling".into()), NOW);
        occupancy.reserve("laptop", "other", "caller", Some("sibling".into()), NOW);
        occupancy.receive_end("sibling", "call");
        assert_eq!(occupancy.calls(NOW), ids(&["other"]));
    }

    #[test]
    fn from_the_caller_of_another_offer() {
        let mut occupancy = CallOccupancy::default();
        occupancy.admit_offer("call", "caller");
        occupancy.receive_end("impostor", "call");
        occupancy.reserve_selected("sibling", "call", "caller", NOW);
        assert_eq!(occupancy.calls(NOW), ids(&["call"]));
    }
}
