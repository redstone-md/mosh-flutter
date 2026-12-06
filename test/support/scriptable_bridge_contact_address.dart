part of 'scriptable_bridge.dart';

/// A contact address and its message requests, held in memory. Tests seed
/// requests and the link; Accept and writes change the seeded requests the
/// way the native runtime does.
mixin _BridgeContactAddress on _ScriptableBridgeState {
  final Map<String, ContactRequestSnapshot> contactRequests = {};
  String contactLink = 'mosh://contact/AQAB';
  ContactOpenResult? contactOpenResult;

  void seedContactRequests(Iterable<ContactRequestSnapshot> requests) {
    for (final request in requests) {
      contactRequests[request.requestId] = request;
    }
  }

  @override
  Future<String> ensureContactAddress({required String displayName}) =>
      runScripted(BridgeMethod.ensureContactAddress,
          {'displayName': displayName}, () => contactLink);

  @override
  Future<String> contactAddressQr({required String displayName}) => runScripted(
      BridgeMethod.contactAddressQr,
      {'displayName': displayName},
      () => '$contactLink#met=AAAA');

  /// The meeting of the shown QR. A confirmation accepts [meetingRequest]
  /// and ends the meeting, as the native runtime does.
  ContactMeeting contactMeetingState =
      const ContactMeeting(status: ContactMeetingStatus.waiting);
  String? meetingRequest;

  @override
  Future<ContactMeeting> contactMeeting({required String qr}) => runScripted(
      BridgeMethod.contactMeeting, {'qr': qr}, () => contactMeetingState);

  @override
  Future<ContactRequestSnapshot> confirmContactMeeting({required String qr}) =>
      runScripted(BridgeMethod.confirmContactMeeting, {'qr': qr}, () {
        contactMeetingState =
            const ContactMeeting(status: ContactMeetingStatus.ended);
        return acceptContactRequest(requestId: meetingRequest!);
      });

  @override
  Future<void> endContactMeeting({required String qr}) =>
      runScripted(BridgeMethod.endContactMeeting, {'qr': qr}, () {
        contactMeetingState =
            const ContactMeeting(status: ContactMeetingStatus.ended);
      });

  @override
  Future<ContactOpenResult> openContactAddress(
          {required String link,
          required String displayName,
          required bool inPerson}) =>
      runScripted(BridgeMethod.openContactAddress,
          {'link': link, 'displayName': displayName, 'inPerson': inPerson}, () {
        final opened = contactOpenResult!;
        if (opened.request case final request?) {
          contactRequests[request.requestId] = request;
        }
        return opened;
      });

  @override
  Future<ContactRequestSnapshot> sendContactRequestText(
          {required String requestId, required String body}) =>
      runScripted(BridgeMethod.sendContactRequestText,
          {'requestId': requestId, 'body': body}, () {
        final request = contactRequests[requestId]!;
        return contactRequests[requestId] = ContactRequestSnapshot(
          requestId: request.requestId,
          incoming: request.incoming,
          name: request.name,
          status: request.status,
          messages: [
            ...request.messages,
            ContactRequestMessage(
                messageId: 'm${request.messages.length}',
                body: body,
                sentAtMs: BigInt.zero,
                own: true),
          ],
          createdMs: request.createdMs,
        );
      });

  @override
  Future<List<ContactRequestSnapshot>> listContactRequests() => runScripted(
      BridgeMethod.listContactRequests,
      const {},
      () => contactRequests.values.toList());

  @override
  Future<void> dismissJoinedContactRequest({required String requestId}) =>
      runScripted(BridgeMethod.dismissJoinedContactRequest,
          {'requestId': requestId}, () => contactRequests.remove(requestId));

  @override
  Future<ContactRequestSnapshot> acceptContactRequest(
          {required String requestId}) =>
      runScripted(BridgeMethod.acceptContactRequest, {'requestId': requestId},
          () {
        final request = contactRequests[requestId]!;
        return contactRequests[requestId] = ContactRequestSnapshot(
          requestId: request.requestId,
          incoming: request.incoming,
          name: request.name,
          status: ContactRequestStatus.accepting,
          messages: request.messages,
          createdMs: request.createdMs,
          chatSessionId: 'chat-${request.requestId}',
        );
      });

  @override
  Future<void> deleteContactRequest({required String requestId}) => runScripted(
      BridgeMethod.deleteContactRequest,
      {'requestId': requestId},
      () => contactRequests.remove(requestId));

  @override
  Future<void> blockContactRequest({required String requestId}) => runScripted(
      BridgeMethod.blockContactRequest,
      {'requestId': requestId},
      () => contactRequests.remove(requestId));

  /// Closes the chat the way the native runtime does after listing its
  /// counterpart.
  @override
  Future<void> blockContactChat({required String sessionId}) => runScripted(
      BridgeMethod.blockContactChat,
      {'sessionId': sessionId},
      () => conversations.sessions.remove(sessionId));

  /// Reset gives the address the next scripted link.
  String resetContactLink = 'mosh://contact/AgAB';

  /// Whether the account has an address to reset.
  bool hasAddress = true;

  @override
  Future<bool> hasContactAddress() =>
      runScripted(BridgeMethod.hasContactAddress, const {}, () => hasAddress);

  @override
  Future<String> resetContactAddress() => runScripted(
      BridgeMethod.resetContactAddress,
      const {},
      () => contactLink = resetContactLink);
}
