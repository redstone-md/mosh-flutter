use super::*;

mod pulled_recently {
    use super::*;

    #[test]
    fn a_device_that_never_pulled() {
        assert!(!pulled_recently(None, Instant::now()));
    }

    #[test]
    fn just_inside_the_interval() {
        let last = Instant::now();
        let now = last + Duration::from_millis(1999);
        assert!(pulled_recently(Some(last), now));
    }

    #[test]
    fn exactly_on_the_interval() {
        let last = Instant::now();
        let now = last + Duration::from_secs(2);
        assert!(!pulled_recently(Some(last), now));
    }

    #[test]
    fn a_clock_that_reads_before_the_last_pull() {
        let now = Instant::now();
        let last = now + Duration::from_secs(1);
        assert!(pulled_recently(Some(last), now));
    }
}

mod awaits_names_from {
    use super::*;

    #[test]
    fn this_device_itself() {
        assert!(!awaits_names_from("own", "own", false, None, "d1"));
    }

    #[test]
    fn a_peer_before_the_initial_sync_completes() {
        assert!(awaits_names_from("own", "peer", false, Some("d1"), "d1"));
    }

    #[test]
    fn a_peer_that_saved_the_same_digest() {
        assert!(!awaits_names_from("own", "peer", true, Some("d1"), "d1"));
    }

    #[test]
    fn a_peer_that_saved_another_digest() {
        assert!(awaits_names_from("own", "peer", true, Some("d0"), "d1"));
    }

    #[test]
    fn a_peer_that_saved_nothing_yet() {
        assert!(awaits_names_from("own", "peer", true, None, "d1"));
    }
}

mod others_pulled {
    use super::*;

    fn device(id: &str) -> DeviceDescriptor {
        DeviceDescriptor {
            device_id: id.into(),
            signing_public_key: String::new(),
            moss_peer_id: String::new(),
            name: String::new(),
        }
    }

    fn pulls(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(device, roster)| (device.to_string(), roster.to_string()))
            .collect()
    }

    #[test]
    fn a_roster_of_this_device_and_the_sender() {
        let devices = [device("own"), device("sender")];
        assert!(others_pulled(&devices, "own", "sender", &pulls(&[]), "r1"));
    }

    #[test]
    fn a_third_device_not_pulled_yet() {
        let devices = [device("own"), device("sender"), device("third")];
        assert!(!others_pulled(&devices, "own", "sender", &pulls(&[]), "r1"));
    }

    #[test]
    fn a_third_device_pulled_under_this_roster() {
        let devices = [device("own"), device("sender"), device("third")];
        let pulled = pulls(&[("third", "r1")]);
        assert!(others_pulled(&devices, "own", "sender", &pulled, "r1"));
    }

    #[test]
    fn a_third_device_pulled_under_an_earlier_roster() {
        let devices = [device("own"), device("sender"), device("third")];
        let pulled = pulls(&[("third", "r0")]);
        assert!(!others_pulled(&devices, "own", "sender", &pulled, "r1"));
    }

    #[test]
    fn a_pull_from_a_device_no_longer_in_the_roster() {
        let devices = [device("own"), device("sender")];
        let pulled = pulls(&[("removed", "r0")]);
        assert!(others_pulled(&devices, "own", "sender", &pulled, "r1"));
    }
}

mod next_page_after {
    use super::*;
    use crate::chat_names::NameVersion;

    fn records(count: usize) -> Vec<NameRecord> {
        (0..count)
            .map(|index| NameRecord {
                key: format!("channel:{index:02}"),
                name: Some("Name".into()),
                version: NameVersion {
                    counter: 1,
                    actor: "peer".into(),
                },
            })
            .collect()
    }

    #[test]
    fn an_empty_page() {
        assert_eq!(next_page_after(&records(0)), None);
    }

    #[test]
    fn a_page_one_short_of_full() {
        assert_eq!(next_page_after(&records(15)), None);
    }

    #[test]
    fn a_full_page() {
        assert_eq!(
            next_page_after(&records(16)),
            Some("channel:15".to_string())
        );
    }
}
