//! In-person meetings (MOSH-175): the QR on the owner's screen carries a
//! one-time secret the shareable link never does. A request that brings it
//! back names who read the screen, and both screens show a short code made
//! from the secret and that request. The owner trusts the chat only once
//! the user saw the same code on the scanner's screen and confirmed it, the
//! way Signal and WhatsApp compare safety numbers: a photo of the QR
//! redeemed first gets nowhere unconfirmed, and a second request with the
//! same secret spoils the meeting. The secret lives a few minutes, only in
//! this process, and dies with its QR.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};

use super::link::PREFIX;

/// Joins the secret to the link in the QR; no contact link contains it.
const MARK: &str = "#met=";
/// How long a QR shown on screen stays good for a meeting.
const LIFETIME_MS: u64 = 10 * 60_000;
const CODE_DOMAIN: &[u8] = b"mosh-meeting-code-v1";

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

/// The code both screens show for the request `request_id`, signed with
/// `request_key`, that brought `secret` back: six digits, "123 456". The
/// owner's device draws `nonce` once the request arrived and hands it back
/// in its acknowledgement, so someone with a photo of the QR who saw the
/// scanner's code cannot pick a request id that makes the same one.
pub(crate) fn code(
    secret: &MeetingSecret,
    nonce: &[u8; 16],
    request_id: &[u8; 16],
    request_key: &[u8; 32],
) -> String {
    let digest = Sha256::new()
        .chain_update(CODE_DOMAIN)
        .chain_update(secret)
        .chain_update(nonce)
        .chain_update(request_id)
        .chain_update(request_key)
        .finalize();
    let number = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

/// Who brought a secret back, as the owner's screen shows them, and the
/// nonce the code was drawn with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scanner {
    pub request_id: [u8; 16],
    pub name: String,
    pub code: String,
    pub nonce: [u8; 16],
}

/// The request that brought a secret back, as the owner received it.
pub(crate) struct Redemption<'a> {
    pub request_id: [u8; 16],
    pub request_key: &'a [u8; 32],
    pub name: &'a str,
}

/// Where a QR this screen showed stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Meeting {
    /// Nobody brought the secret back yet.
    Waiting,
    /// One request did; the user compares the codes.
    Scanned(Scanner),
    /// Two requests did, so nobody is trusted from it.
    Spoiled,
    /// Confirmed, declined, closed, expired, or never shown here.
    Ended,
}

struct Shown {
    secret: MeetingSecret,
    until: u64,
    meeting: Meeting,
}

/// The QRs this device's screen shows.
#[derive(Default)]
pub(crate) struct Meetings(Vec<Shown>);

impl Meetings {
    /// A new secret for a QR shown now.
    pub fn issue(&mut self, now: u64) -> MeetingSecret {
        self.forget_expired(now);
        let secret = rand::random();
        self.0.push(Shown {
            secret,
            until: now + LIFETIME_MS,
            meeting: Meeting::Waiting,
        });
        secret
    }

    /// A request brought `secret` back. The first names the scanner, with
    /// a code drawn now; a repeat of it changes nothing, and any other
    /// request spoils the meeting.
    pub fn redeem(&mut self, secret: &MeetingSecret, by: Redemption, now: u64) {
        self.forget_expired(now);
        let Some(shown) = self.0.iter_mut().find(|shown| shown.secret == *secret) else {
            return;
        };
        shown.meeting = match &shown.meeting {
            Meeting::Waiting => {
                let nonce = rand::random();
                Meeting::Scanned(Scanner {
                    request_id: by.request_id,
                    name: by.name.to_string(),
                    code: code(secret, &nonce, &by.request_id, by.request_key),
                    nonce,
                })
            }
            Meeting::Scanned(first) if first.request_id == by.request_id => return,
            _ => Meeting::Spoiled,
        };
    }

    /// The nonce to hand back to the request `request_id` while it is the
    /// one scanner of a meeting.
    pub fn nonce_for(&self, request_id: &[u8; 16]) -> Option<[u8; 16]> {
        self.0.iter().find_map(|shown| match &shown.meeting {
            Meeting::Scanned(scanner) if scanner.request_id == *request_id => Some(scanner.nonce),
            _ => None,
        })
    }

    pub fn view(&mut self, secret: &MeetingSecret, now: u64) -> Meeting {
        self.forget_expired(now);
        self.0
            .iter()
            .find(|shown| shown.secret == *secret)
            .map_or(Meeting::Ended, |shown| shown.meeting.clone())
    }

    /// The user saw the scanner's code: the request to trust, once. The
    /// meeting ends either way.
    pub fn confirm(&mut self, secret: &MeetingSecret, now: u64) -> Option<[u8; 16]> {
        let scanned = match self.view(secret, now) {
            Meeting::Scanned(scanner) => Some(scanner.request_id),
            _ => None,
        };
        self.end(secret);
        scanned
    }

    /// The QR closed or the user declined: the secret counts for nobody.
    pub fn end(&mut self, secret: &MeetingSecret) {
        self.0.retain(|shown| shown.secret != *secret);
    }

    fn forget_expired(&mut self, now: u64) {
        self.0.retain(|shown| shown.until > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [9; 32];

    fn by(id: u8) -> Redemption<'static> {
        Redemption {
            request_id: [id; 16],
            request_key: &KEY,
            name: "scanner",
        }
    }

    fn scanner_of(meeting: Meeting) -> Option<[u8; 16]> {
        match meeting {
            Meeting::Scanned(scanner) => Some(scanner.request_id),
            _ => None,
        }
    }

    #[test]
    fn a_secret_names_its_first_scanner_and_a_second_one_spoils_it() {
        let mut meetings = Meetings::default();
        let secret = meetings.issue(0);
        assert_eq!(meetings.view(&secret, 1), Meeting::Waiting);
        meetings.redeem(&secret, by(1), 1);
        let first = meetings.view(&secret, 2);
        meetings.redeem(&secret, by(1), 2);
        assert_eq!(meetings.view(&secret, 3), first, "a repeat changes nothing");
        assert_eq!(scanner_of(first), Some([1; 16]));
        assert!(meetings.nonce_for(&[1; 16]).is_some());

        meetings.redeem(&secret, by(2), 4);
        assert_eq!(meetings.view(&secret, 5), Meeting::Spoiled);
        assert_eq!(meetings.nonce_for(&[1; 16]), None);
        assert_eq!(meetings.confirm(&secret, 6), None);
    }

    #[test]
    fn a_secret_counts_once_and_only_while_its_qr_is_shown() {
        let mut meetings = Meetings::default();
        let confirmed = meetings.issue(0);
        meetings.redeem(&confirmed, by(1), 1);
        assert_eq!(meetings.confirm(&confirmed, 2), Some([1; 16]));
        meetings.redeem(&confirmed, by(2), 3);
        assert_eq!(meetings.confirm(&confirmed, 4), None);

        let closed = meetings.issue(0);
        meetings.end(&closed);
        meetings.redeem(&closed, by(3), 1);
        assert_eq!(meetings.view(&closed, 2), Meeting::Ended);

        let stale = meetings.issue(0);
        meetings.redeem(&stale, by(4), LIFETIME_MS);
        assert_eq!(meetings.confirm(&stale, LIFETIME_MS), None);
    }

    #[test]
    fn each_request_and_owner_draw_gets_its_own_six_digit_code() {
        let first = code(&[1; 16], &[6; 16], &[2; 16], &[3; 32]);
        assert_eq!(first, code(&[1; 16], &[6; 16], &[2; 16], &[3; 32]));
        assert_ne!(first, code(&[1; 16], &[7; 16], &[2; 16], &[3; 32]));
        assert_ne!(first, code(&[1; 16], &[6; 16], &[4; 16], &[3; 32]));
        assert_ne!(first, code(&[1; 16], &[6; 16], &[2; 16], &[5; 32]));
        assert_eq!(first.len(), 7);
        assert!(first.chars().all(|c| c.is_ascii_digit() || c == ' '));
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
