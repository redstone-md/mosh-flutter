//! In-person meetings (MOSH-175): the QR on the owner's screen carries a
//! one-time secret the shareable link never does. A request that brings it
//! back proves its opener read this screen, so the owner trusts the chat it
//! becomes as the opener does. The secret lives a few minutes, only in this
//! process, and counts once.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

use super::link::PREFIX;

/// Joins the secret to the link in the QR; no contact link contains it.
const MARK: &str = "#met=";
/// How long a QR shown on screen stays good for a meeting.
const LIFETIME_MS: u64 = 10 * 60_000;

pub(crate) type MeetingSecret = [u8; 16];

/// The QR text: `link` with a fresh `secret`.
pub(crate) fn on_screen(link: &str, secret: &MeetingSecret) -> String {
    format!("{link}{MARK}{}", URL_SAFE_NO_PAD.encode(secret))
}

/// The contact link in `raw`, and the meeting secret when `raw` is a QR's
/// text. A damaged secret is dropped; the link stays usable.
pub(crate) fn split(raw: &str) -> (&str, Option<MeetingSecret>) {
    let Some((link, secret)) = raw.strip_prefix(PREFIX).and_then(|_| raw.split_once(MARK)) else {
        return (raw, None);
    };
    let secret = URL_SAFE_NO_PAD
        .decode(secret)
        .ok()
        .and_then(|bytes| bytes.try_into().ok());
    (link, secret)
}

/// The secrets this device's screen showed and nobody used yet.
#[derive(Default)]
pub(crate) struct Meetings(Vec<(MeetingSecret, u64)>);

impl Meetings {
    /// A new secret for a QR shown now.
    pub fn issue(&mut self, now: u64) -> MeetingSecret {
        self.forget_expired(now);
        let secret = rand::random();
        self.0.push((secret, now + LIFETIME_MS));
        secret
    }

    /// Whether `secret` is one this screen showed that is still good; it is
    /// used up either way.
    pub fn redeem(&mut self, secret: &MeetingSecret, now: u64) -> bool {
        self.forget_expired(now);
        let before = self.0.len();
        self.0.retain(|(shown, _)| shown != secret);
        self.0.len() != before
    }

    fn forget_expired(&mut self, now: u64) {
        self.0.retain(|(_, until)| *until > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_counts_once_and_only_while_the_qr_is_fresh() {
        let mut meetings = Meetings::default();
        let used = meetings.issue(0);
        let stale = meetings.issue(0);
        assert!(meetings.redeem(&used, 1));
        assert!(!meetings.redeem(&used, 2));
        assert!(!meetings.redeem(&stale, LIFETIME_MS));
        assert!(!meetings.redeem(&[7; 16], 3));
    }

    #[test]
    fn the_qr_text_gives_back_the_link_and_its_secret() {
        let link = format!("{PREFIX}AAAA");
        let secret = [5; 16];
        assert_eq!(
            split(&on_screen(&link, &secret)),
            (link.as_str(), Some(secret))
        );
        assert_eq!(split(&link), (link.as_str(), None));
        assert_eq!(
            split("mosh://dm/x#met=AAAA"),
            ("mosh://dm/x#met=AAAA", None)
        );
    }
}
