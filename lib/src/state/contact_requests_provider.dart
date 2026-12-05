import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/gateway/bridge_facade.dart';
import 'package:mosh/src/gateway/conversation_target.dart';
import 'package:mosh/src/rust/api/contact_address.dart'
    show
        ContactAddressErrorKind,
        ContactAddressFailure,
        ContactMeeting,
        ContactOpenResult;
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/conversation_providers.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/session_providers.dart' show inviteFlowProvider;

/// Message requests (ADR 0056): incoming ones waiting for Accept and the
/// ones this installation sent. The app's poll refreshes it. An incoming
/// request leaves the list once its chat exists; a sent one names its chat
/// until the app has opened that chat and dismissed it.
final contactRequestsProvider = AsyncNotifierProvider<ContactRequestsNotifier,
    List<ContactRequestSnapshot>>(ContactRequestsNotifier.new);

/// One request by id, or null once it is gone.
final contactRequestProvider = Provider.family<ContactRequestSnapshot?, String>(
    (ref, requestId) => ref
        .watch(contactRequestsProvider)
        .value
        ?.where((request) => request.requestId == requestId)
        .firstOrNull);

extension JoinedContactRequest on ContactRequestSnapshot {
  /// The chat a request this installation sent became, once it joined.
  /// An incoming request names its chat from Accept on, before it exists.
  String? get joinedChat => incoming ? null : chatSessionId;
}

class ContactRequestsNotifier
    extends AsyncNotifier<List<ContactRequestSnapshot>> {
  @override
  Future<List<ContactRequestSnapshot>> build() =>
      ref.watch(bridgeFacadeProvider).listContactRequests();

  /// Reads started, and the latest whose list is shown.
  int _started = 0;
  int _shown = 0;

  /// A background refresh never replaces a list that is still loading. A
  /// read that ends after a later one was shown is stale and dropped, such
  /// as a poll begun before a Delete.
  Future<void> refresh({bool background = false}) async {
    if (background && state.isLoading) return;
    final startedUnder = ref;
    final read = ++_started;
    final next = await AsyncValue.guard(
        () => startedUnder.read(bridgeFacadeProvider).listContactRequests());
    if (!startedUnder.mounted || (background && next.hasError)) return;
    if (read < _shown) return;
    _shown = read;
    state = next;
  }

  /// Opens a contact link as [displayName]: the request it led to, or the
  /// chat an earlier request became. [inPerson] as the facade takes it.
  Future<ContactOpenResult> open(String link, String displayName,
      {required bool inPerson}) async {
    final startedUnder = ref;
    final opened = await startedUnder
        .read(bridgeFacadeProvider)
        .openContactAddress(
            link: link, displayName: displayName, inPerson: inPerson);
    if (startedUnder.mounted) {
      await refresh();
      if (opened.chatSessionId != null && startedUnder.mounted) {
        await startedUnder
            .read(conversationListProvider(ConversationKind.dm).notifier)
            .refresh();
      }
    }
    return opened;
  }

  Future<void> write(String requestId, String body) => _changed((bridge) =>
      bridge.sendContactRequestText(requestId: requestId, body: body));

  /// The chat a sent request became is open: the request leaves the list.
  Future<void> dismissJoined(String requestId) => _changed(
      (bridge) => bridge.dismissJoinedContactRequest(requestId: requestId));

  Future<void> accept(String requestId) =>
      _changed((bridge) => bridge.acceptContactRequest(requestId: requestId));

  /// Removes a request for good; the opener is not told.
  Future<void> delete(String requestId) =>
      _changed((bridge) => bridge.deleteContactRequest(requestId: requestId));

  /// Removes a request and refuses every later one from its opener.
  Future<void> block(String requestId) =>
      _changed((bridge) => bridge.blockContactRequest(requestId: requestId));

  /// The scanner of the QR [qr] shows the same code: their request is
  /// accepted and the chat trusted.
  Future<void> confirmMeeting(String qr) =>
      _changed((bridge) => bridge.confirmContactMeeting(qr: qr));

  /// The QR [qr] is closed or its codes differ: it trusts nobody.
  Future<void> endMeeting(String qr) =>
      ref.read(bridgeFacadeProvider).endContactMeeting(qr: qr);

  Future<void> _changed(
      Future<void> Function(BridgeFacade bridge) action) async {
    final startedUnder = ref;
    await action(startedUnder.read(bridgeFacadeProvider));
    if (startedUnder.mounted) await refresh();
  }
}

/// Who scanned the QR shown with the text [qr], read again with every
/// refresh of the requests, since a scan arrives as a request.
final contactMeetingProvider =
    FutureProvider.autoDispose.family<ContactMeeting, String>((ref, qr) {
  ref.watch(contactRequestsProvider);
  return ref.watch(bridgeFacadeProvider).contactMeeting(qr: qr);
});

/// This account's contact link, signed with the current display name. The
/// first read creates the address; later reads return the same one. A
/// linked device may first fetch the account's address from its other
/// devices, which the runtime reports as `syncing` for up to 10 s; that is
/// read again every 2 s. Any other failure is shown as it is: an
/// unavailable address stays unavailable until the screen is opened again.
final contactAddressProvider =
    AsyncNotifierProvider.autoDispose<ContactAddressNotifier, String>(
  ContactAddressNotifier.new,
  retry: (attempt, error) => switch (error) {
    ContactAddressFailure(kind: ContactAddressErrorKind.syncing)
        when attempt < 10 =>
      const Duration(seconds: 2),
    _ => null,
  },
);

class ContactAddressNotifier extends AsyncNotifier<String> {
  @override
  Future<String> build() {
    final name =
        ref.watch(inviteFlowProvider.select((f) => f.senderDisplayName));
    return ref
        .watch(bridgeFacadeProvider)
        .ensureContactAddress(displayName: name);
  }

  /// The text of this device's QR: the link and a one-time secret, so the
  /// person whose camera reads it is trusted here too (MOSH-175).
  Future<String> qr() => ref.read(bridgeFacadeProvider).contactAddressQr(
      displayName: ref.read(inviteFlowProvider).senderDisplayName);

  /// Replaces the address with a new one. A failure is thrown to the caller
  /// and leaves the shown link as it was.
  Future<void> reset() async {
    final startedUnder = ref;
    final link =
        await startedUnder.read(bridgeFacadeProvider).resetContactAddress();
    if (startedUnder.mounted) state = AsyncData(link);
  }
}
