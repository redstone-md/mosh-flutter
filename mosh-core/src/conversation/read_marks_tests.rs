//! A read mark's arithmetic on plain logs: no store, no runtime.
use super::*;
use crate::conversation::test_message::TestMessage;
use crate::message_deletion::MessageMetadata;

const FLOOR: u64 = 1_000;
const NOW: u64 = 9_999;

fn from(author: &str, id: &str, at: u64) -> TestMessage {
    TestMessage::new(author, "hi").at(at).with_id(id)
}

fn claiming_own(mut message: TestMessage, is_own: bool) -> TestMessage {
    message.metadata = Some(MessageMetadata {
        is_own: Some(is_own),
        ..Default::default()
    });
    message
}

fn mark(seen: u32) -> ReadMark {
    ReadMark {
        floor_ms: FLOOR,
        seen,
    }
}

fn unread(count: u32, first: Option<&str>) -> UnreadState {
    UnreadState {
        count,
        first_unread_message_id: first.map(str::to_string),
    }
}

mod starting_after {
    use super::*;

    #[test]
    fn a_log_with_messages() {
        let log = [from("bob", "a", 500), from("bob", "b", 700)];
        assert_eq!(
            ReadMark::starting_after(&log, NOW),
            ReadMark {
                floor_ms: 701,
                seen: 0
            }
        );
    }

    #[test]
    fn an_empty_log() {
        assert_eq!(
            ReadMark::starting_after::<TestMessage>(&[], NOW),
            ReadMark {
                floor_ms: NOW,
                seen: 0
            }
        );
    }

    #[test]
    fn a_log_whose_messages_carry_no_time() {
        assert_eq!(
            ReadMark::starting_after(&[TestMessage::new("bob", "hi")], NOW),
            ReadMark {
                floor_ms: NOW,
                seen: 0
            }
        );
    }

    // Held history must stay read even beside a forged timestamp.
    #[test]
    fn a_message_stamped_at_the_end_of_time() {
        let log = [from("bob", "held", 500), from("bob", "forged", u64::MAX)];
        assert_eq!(
            ReadMark::starting_after(&log, NOW),
            ReadMark {
                floor_ms: u64::MAX,
                seen: 0
            }
        );
    }
}

mod state {
    use super::*;

    #[test]
    fn someone_elses_message_after_the_floor() {
        let log = [from("bob", "m1", FLOOR + 1)];
        assert_eq!(mark(0).state(&log, "alice"), unread(1, Some("m1")));
    }

    #[test]
    fn a_message_exactly_at_the_floor() {
        let log = [from("bob", "m1", FLOOR)];
        assert_eq!(mark(0).state(&log, "alice"), unread(1, Some("m1")));
    }

    #[test]
    fn a_message_just_before_the_floor() {
        let log = [from("bob", "m1", FLOOR - 1)];
        assert_eq!(mark(0).state(&log, "alice"), unread(0, None));
    }

    #[test]
    fn a_message_with_no_time() {
        let log = [TestMessage::new("bob", "hi").with_id("m1")];
        assert_eq!(mark(0).state(&log, "alice"), unread(1, Some("m1")));
    }

    #[test]
    fn an_own_message() {
        let log = [from("alice", "m1", FLOOR + 1)];
        assert_eq!(mark(0).state(&log, "alice"), unread(0, None));
    }

    #[test]
    fn a_message_whose_record_claims_to_be_own() {
        let log = [claiming_own(from("bob", "m1", FLOOR + 1), true)];
        assert_eq!(mark(0).state(&log, "alice"), unread(0, None));
    }

    // Recovered group records never claim ownership; the author decides.
    #[test]
    fn an_own_message_whose_record_claims_otherwise() {
        let log = [claiming_own(from("alice", "m1", FLOOR + 1), false)];
        assert_eq!(mark(0).state(&log, "alice"), unread(0, None));
    }

    #[test]
    fn a_call_log_entry() {
        let log = [crate::private_dm_runtime::ChatMessage {
            metadata: None,
            from_device: "bob".into(),
            body: String::new(),
            message_id: Some("call".into()),
            sent_at_ms: Some(FLOOR + 1),
            attachment: None,
            call_event: Some(crate::private_dm_runtime::CallEvent {
                kind: "missed".into(),
                duration_ms: 0,
                call_id: "call-1".into(),
            }),
            delivery_status: None,
            delivery_error: None,
            retryable: None,
            retry_count: None,
            read: None,
        }];
        assert_eq!(mark(0).state(&log, "alice"), unread(0, None));
    }

    // The divider sits in send order whatever order messages arrived in.
    #[test]
    fn messages_heard_out_of_send_order() {
        let log = [
            from("bob", "newer", FLOOR + 10),
            from("bob", "older", FLOOR + 5),
        ];
        assert_eq!(mark(0).state(&log, "alice"), unread(2, Some("older")));
    }

    #[test]
    fn two_messages_sent_at_the_same_time() {
        let log = [from("bob", "b", FLOOR + 1), from("bob", "a", FLOOR + 1)];
        assert_eq!(mark(0).state(&log, "alice"), unread(2, Some("a")));
    }

    #[test]
    fn one_of_two_messages_seen() {
        let log = [from("bob", "m1", FLOOR + 1), from("bob", "m2", FLOOR + 2)];
        assert_eq!(mark(1).state(&log, "alice"), unread(1, Some("m2")));
    }

    // Hiding a seen message must not hide the next one.
    #[test]
    fn a_seen_message_the_user_hid() {
        let mut hidden = from("bob", "m1", FLOOR + 1);
        hidden.metadata = Some(MessageMetadata {
            deletion: Some(crate::message_deletion::DeletionMarker {
                scope: crate::message_deletion::DeleteScope::ForMe,
                status: crate::message_deletion::DeletionStatus::Confirmed,
                administrator: None,
            }),
            ..Default::default()
        });
        let log = [hidden, from("bob", "m2", FLOOR + 2)];
        assert_eq!(mark(1).state(&log, "alice"), unread(1, Some("m2")));
    }

    #[test]
    fn more_seen_than_the_log_holds() {
        let log = [from("bob", "m1", FLOOR + 1)];
        assert_eq!(mark(3).state(&log, "alice"), unread(0, None));
    }
}
