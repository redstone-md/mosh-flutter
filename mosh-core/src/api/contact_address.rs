//! The contact address bridge (ADR 0056). Every command runs on the DM
//! runtime, which hosts the address and turns accepted requests into chats.
use crate::contact_address::{ContactAddressError, ContactOpened, ContactRequestSnapshot, Meeting};
use flutter_rust_bridge::frb;

/// What the caller can do about a failed contact address action.
#[frb(non_opaque)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactAddressErrorKind {
    /// This build cannot host or open addresses; invitations still work.
    Unavailable,
    /// The link is damaged, forged or not a contact link.
    InvalidLink,
    /// The link is this account's own address.
    OwnAddress,
    /// The request is gone.
    MissingRequest,
    Failed,
    /// The request already carries as many texts as it may before Accept,
    /// or this text is too long.
    TextLimit,
    /// The address is being fetched from a linked device; ask again shortly.
    Syncing,
}

#[frb(non_opaque)]
#[frb(dart_code = "
    @override
    String toString() => message;
")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactAddressFailure {
    pub kind: ContactAddressErrorKind,
    pub message: String,
}

impl From<ContactAddressError> for ContactAddressFailure {
    fn from(error: ContactAddressError) -> Self {
        let kind = match &error {
            ContactAddressError::Unavailable => ContactAddressErrorKind::Unavailable,
            ContactAddressError::InvalidLink => ContactAddressErrorKind::InvalidLink,
            ContactAddressError::OwnAddress => ContactAddressErrorKind::OwnAddress,
            ContactAddressError::MissingRequest => ContactAddressErrorKind::MissingRequest,
            ContactAddressError::Failed(_) => ContactAddressErrorKind::Failed,
            ContactAddressError::TextLimit => ContactAddressErrorKind::TextLimit,
            ContactAddressError::Syncing => ContactAddressErrorKind::Syncing,
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

/// What opening a link led to: exactly one of the two is set.
#[frb(non_opaque)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactOpenResult {
    /// A new or the existing request to this address.
    pub request: Option<ContactRequestSnapshot>,
    /// The chat an earlier request to this address became.
    pub chat_session_id: Option<String>,
}

fn runtime() -> Result<
    std::sync::MutexGuard<'static, crate::private_dm_runtime::PrivateDmRuntime>,
    ContactAddressFailure,
> {
    super::private_dm::ensure_runtime()
        .map_err(|error| ContactAddressError::Failed(error.to_string()).into())
}

/// This account's contact link signed with `display_name`. The address is
/// created on the first call and the same one is returned afterwards.
pub fn ensure_contact_address(display_name: String) -> Result<String, ContactAddressFailure> {
    Ok(runtime()?.ensure_contact_address(&display_name)?)
}

/// The text of this device's contact QR: the link and a one-time secret,
/// so the person whose camera reads it is met in person on both sides.
pub fn contact_address_qr(display_name: String) -> Result<String, ContactAddressFailure> {
    Ok(runtime()?.contact_address_qr(&display_name)?)
}

/// Where the in-person meeting of a QR this device shows stands.
#[frb(non_opaque)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactMeetingStatus {
    /// Nobody scanned the QR yet.
    Waiting,
    /// Someone did: their name and code wait for the user's confirmation.
    Scanned,
    /// Two people did, so the QR trusts nobody.
    Spoiled,
    /// Confirmed, declined, closed or expired.
    Ended,
}

/// The meeting the QR dialog shows: who scanned it and the code their
/// screen shows, once someone did.
#[frb(non_opaque)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactMeeting {
    pub status: ContactMeetingStatus,
    pub name: Option<String>,
    pub code: Option<String>,
}

impl From<Meeting> for ContactMeeting {
    fn from(meeting: Meeting) -> Self {
        let (status, scanner) = match meeting {
            Meeting::Waiting => (ContactMeetingStatus::Waiting, None),
            Meeting::Scanned(scanner) => (ContactMeetingStatus::Scanned, Some(scanner)),
            Meeting::Spoiled => (ContactMeetingStatus::Spoiled, None),
            Meeting::Ended => (ContactMeetingStatus::Ended, None),
        };
        let (name, code) = scanner.map(|s| (s.name, s.code)).unzip();
        Self { status, name, code }
    }
}

/// Where the meeting of `qr`, the text [`contact_address_qr`] gave, stands.
pub fn contact_meeting(qr: String) -> Result<ContactMeeting, ContactAddressFailure> {
    Ok(runtime()?.contact_meeting(&qr).into())
}

/// The user saw the scanner's code on its screen: its request is accepted
/// and its chat trusted on both sides.
pub fn confirm_contact_meeting(
    qr: String,
) -> Result<ContactRequestSnapshot, ContactAddressFailure> {
    Ok(runtime()?.confirm_contact_meeting(&qr)?)
}

/// The QR dialog closed, or the user said the scanner is someone else: the
/// QR's secret trusts nobody.
pub fn end_contact_meeting(qr: String) -> Result<(), ContactAddressFailure> {
    runtime()?.end_contact_meeting(&qr);
    Ok(())
}

/// Opens a `mosh://contact/` link: the chat or request that already came
/// from it, or a new request introduced as `display_name`. `in_person`
/// says the link was scanned from the owner's screen, which trusts the chat
/// it becomes with the direct path.
pub fn open_contact_address(
    link: String,
    display_name: String,
    in_person: bool,
) -> Result<ContactOpenResult, ContactAddressFailure> {
    Ok(
        match runtime()?.open_contact_address(&link, &display_name, in_person)? {
            ContactOpened::Request(request) => ContactOpenResult {
                request: Some(request),
                chat_session_id: None,
            },
            ContactOpened::Chat(session_id) => ContactOpenResult {
                request: None,
                chat_session_id: Some(session_id),
            },
        },
    )
}

/// Writes one more text in an outgoing request.
pub fn send_contact_request_text(
    request_id: String,
    body: String,
) -> Result<ContactRequestSnapshot, ContactAddressFailure> {
    Ok(runtime()?.send_contact_request_text(&request_id, body)?)
}

/// Incoming requests waiting for a decision and this installation's
/// outgoing requests. A read changes nothing.
pub fn list_contact_requests() -> Result<Vec<ContactRequestSnapshot>, ContactAddressFailure> {
    Ok(runtime()?.list_contact_requests()?)
}

/// The app opened the chat a sent request became: the request leaves the
/// list. Until then every read names that chat.
pub fn dismiss_joined_contact_request(request_id: String) -> Result<(), ContactAddressFailure> {
    Ok(runtime()?.dismiss_joined_contact_request(&request_id)?)
}

/// Accepts an incoming request; the chat appears once the opener joins.
pub fn accept_contact_request(
    request_id: String,
) -> Result<ContactRequestSnapshot, ContactAddressFailure> {
    Ok(runtime()?.accept_contact_request(&request_id)?)
}

/// Deletes a request: an incoming one does not come back from repeats, an
/// outgoing one is withdrawn. The opener is told nothing.
pub fn delete_contact_request(request_id: String) -> Result<(), ContactAddressFailure> {
    Ok(runtime()?.delete_contact_request(&request_id)?)
}

/// Deletes an incoming request and drops every later request from its
/// opener.
pub fn block_contact_request(request_id: String) -> Result<(), ContactAddressFailure> {
    Ok(runtime()?.block_contact_request(&request_id)?)
}

/// Blocks the counterpart of a personal chat from writing through the
/// address again and closes the chat.
pub fn block_contact_chat(session_id: String) -> Result<(), ContactAddressFailure> {
    Ok(runtime()?.block_contact_chat(&session_id)?)
}

/// Whether this account has a contact address yet; asking creates none.
/// Removing a device offers a reset only when there is one.
pub fn has_contact_address() -> Result<bool, ContactAddressFailure> {
    Ok(runtime()?.has_contact_address()?)
}

/// Replaces this account's contact address with a new one under the same
/// name and returns its link. Chats keep working and requests already
/// received can still be decided; the old link admits no one new.
pub fn reset_contact_address() -> Result<String, ContactAddressFailure> {
    Ok(runtime()?.reset_contact_address()?)
}
