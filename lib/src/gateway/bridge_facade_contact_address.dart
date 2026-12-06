part of 'bridge_facade.dart';

/// The contact address (ADR 0056): this account's lasting link, and the
/// message requests that come in through it or go out through others'.
mixin ContactAddressBridge {
  Future<String> ensureContactAddress({required String displayName}) =>
      contact_api.ensureContactAddress(displayName: displayName);

  /// The text of this device's QR: the link and a one-time secret only the
  /// screen shows, so the owner trusts whoever's camera reads it.
  Future<String> contactAddressQr({required String displayName}) =>
      contact_api.contactAddressQr(displayName: displayName);

  /// Who scanned the QR [qr] and the code their screen shows, once
  /// someone did.
  Future<ContactMeeting> contactMeeting({required String qr}) =>
      contact_api.contactMeeting(qr: qr);

  /// The scanner's screen shows the same code: its request is accepted and
  /// its chat trusted.
  Future<ContactRequestSnapshot> confirmContactMeeting({required String qr}) =>
      contact_api.confirmContactMeeting(qr: qr);

  /// The QR closed or the codes differ: the QR trusts nobody.
  Future<void> endContactMeeting({required String qr}) =>
      contact_api.endContactMeeting(qr: qr);

  /// [inPerson]: the link was read off the other person's screen with the
  /// camera, so the contact starts trusted with the direct path (MOSH-175).
  Future<ContactOpenResult> openContactAddress(
          {required String link,
          required String displayName,
          required bool inPerson}) =>
      contact_api.openContactAddress(
          link: link, displayName: displayName, inPerson: inPerson);

  Future<ContactRequestSnapshot> sendContactRequestText(
          {required String requestId, required String body}) =>
      contact_api.sendContactRequestText(requestId: requestId, body: body);

  Future<List<ContactRequestSnapshot>> listContactRequests() =>
      contact_api.listContactRequests();

  Future<void> dismissJoinedContactRequest({required String requestId}) =>
      contact_api.dismissJoinedContactRequest(requestId: requestId);

  Future<ContactRequestSnapshot> acceptContactRequest(
          {required String requestId}) =>
      contact_api.acceptContactRequest(requestId: requestId);

  Future<void> deleteContactRequest({required String requestId}) =>
      contact_api.deleteContactRequest(requestId: requestId);

  Future<void> blockContactRequest({required String requestId}) =>
      contact_api.blockContactRequest(requestId: requestId);

  Future<void> blockContactChat({required String sessionId}) =>
      contact_api.blockContactChat(sessionId: sessionId);

  Future<String> resetContactAddress() => contact_api.resetContactAddress();

  /// Whether the account has an address yet; asking creates none.
  Future<bool> hasContactAddress() => contact_api.hasContactAddress();
}
