//! What the test contact writes back in a chat. Decided from the chat's
//! history alone, so a restart neither repeats nor skips an answer.

use mosh_core::private_dm_runtime::ChatMessage;

/// The first message of every chat: who this contact is and what it does.
pub const WELCOME: &str = "Hi, I'm the Mosh test contact. I repeat every message you send me, \
and when you call me, you hear your own voice played back.";

/// The texts to send in a chat whose history is `messages`, oldest first,
/// where this side calls itself `own_name`: the welcome when it has not
/// written yet, then every text the other side sent after its last answer.
pub fn replies(messages: &[ChatMessage], own_name: &str) -> Vec<String> {
    let texts: Vec<&ChatMessage> = messages.iter().filter(|message| is_text(message)).collect();
    let last_own = texts.iter().rposition(|message| is_own(message, own_name));
    let unanswered = texts[last_own.map_or(0, |index| index + 1)..]
        .iter()
        .map(|message| message.body.clone());
    let welcome = last_own.is_none().then(|| WELCOME.to_string());
    welcome.into_iter().chain(unanswered).collect()
}

/// A written message: not a call record and not an attachment without text.
fn is_text(message: &ChatMessage) -> bool {
    message.call_event.is_none() && !message.body.trim().is_empty()
}

/// The app's rule: the message's own flag, else the sender's device name.
fn is_own(message: &ChatMessage, own_name: &str) -> bool {
    (message.metadata.as_ref())
        .and_then(|metadata| metadata.is_own)
        .unwrap_or(message.from_device == own_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mosh_core::private_dm_runtime::CallEvent;

    const ME: &str = "Mosh test contact";

    fn text(from: &str, body: &str) -> ChatMessage {
        ChatMessage {
            metadata: None,
            from_device: from.into(),
            body: body.into(),
            message_id: None,
            sent_at_ms: None,
            attachment: None,
            call_event: None,
            delivery_status: None,
            delivery_error: None,
            retryable: None,
            retry_count: None,
            read: None,
        }
    }

    #[test]
    fn a_new_chat_gets_the_welcome_and_the_echo() {
        let history = [text("Reviewer", "hello")];
        assert_eq!(replies(&history, ME), [WELCOME, "hello"]);
    }

    #[test]
    fn only_what_came_after_the_last_answer_is_repeated() {
        let history = [
            text(ME, WELCOME),
            text("Reviewer", "one"),
            text(ME, "one"),
            text("Reviewer", "two"),
            text("Reviewer", "three"),
        ];
        assert_eq!(replies(&history, ME), ["two", "three"]);
    }

    #[test]
    fn an_answered_chat_needs_nothing() {
        let history = [text(ME, WELCOME), text("Reviewer", "hi"), text(ME, "hi")];
        assert!(replies(&history, ME).is_empty());
    }

    #[test]
    fn call_records_and_empty_bodies_are_not_repeated() {
        let mut call = text("Reviewer", "");
        call.call_event = Some(CallEvent {
            kind: "completed".into(),
            duration_ms: 1000,
            call_id: "c".into(),
        });
        let history = [text(ME, WELCOME), call, text("Reviewer", " ")];
        assert!(replies(&history, ME).is_empty());
    }

    #[test]
    fn the_own_flag_wins_over_the_device_name() {
        let mut mine = text("Reviewer", "sent from here");
        mine.metadata = Some(mosh_core::message_deletion::MessageMetadata {
            is_own: Some(true),
            ..Default::default()
        });
        let history = [mine, text("Reviewer", "hi")];
        assert_eq!(replies(&history, ME), ["hi"]);
    }
}
