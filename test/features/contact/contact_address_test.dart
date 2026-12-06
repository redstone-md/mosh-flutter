// Contact addresses (ADR 0056) through the app's real routes: opening a
// link from the join step, the requests in the chat list, Accept, and the
// "My address" card beside one-time invitations.
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart' show GoRouter;

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/contact/contact_request_screen.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/invite_paste/invite_paste_screen.dart';
import 'package:mosh/src/features/onboarding/chat_create_step.dart';
import 'package:mosh/src/features/onboarding/link_joiner.dart'
    show InPersonLink;
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/routing/mosh_shell.dart' show ChatPaneWelcome;
import 'package:mosh/src/rust/api/contact_address.dart';
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import '../../support/contrast.dart';
import '../../support/gateway_snapshots.dart';
import '../../support/pump.dart';
import '../../support/pump_route.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

const _link = 'mosh://contact/AQBhbmlh';

/// [finder] inside the request screen, not in the chat list beside it.
Finder onScreen(Finder finder) =>
    find.descendant(of: find.byType(ContactRequestScreen), matching: finder);

ContactRequestSnapshot _request({
  required bool incoming,
  ContactRequestStatus status = ContactRequestStatus.sending,
  List<String> texts = const [],
  String? chat,
}) =>
    ContactRequestSnapshot(
      requestId: 'r1',
      incoming: incoming,
      name: 'Аня',
      status: status,
      messages: [
        for (final (index, body) in texts.indexed)
          ContactRequestMessage(
              messageId: 'm$index',
              body: body,
              sentAtMs: BigInt.from(index),
              own: !incoming),
      ],
      createdMs: BigInt.zero,
      chatSessionId: chat,
    );

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<GoRouter> pumpAt(WidgetTester tester, String location) {
    tester.view
      ..physicalSize = const Size(1280, 1100)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    return pumpRoute(tester, location, overrides: [
      bridgeFacadeProvider.overrideWithValue(bridge),
      gatewayProvider.overrideWithValue(gateway),
    ]);
  }

  AppLocalizations strings(WidgetTester tester) =>
      AppLocalizations.of(tester.element(find.byType(Scaffold).first))!;

  Future<void> connect(WidgetTester tester, String link) async {
    await tester.enterText(find.byType(TextField), link);
    await tester.pump();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();
  }

  // The QR people show each other is the contact address: read with the
  // camera it opens the request in person, so the chat starts trusted
  // (MOSH-175). A pasted one, as below, does not.
  testWidgets('a contact link read in person opens the request in person',
      (tester) async {
    bridge.contactOpenResult =
        ContactOpenResult(request: _request(incoming: false));
    final router = await pumpAt(tester, AppRoutes.chat);
    router.go(AppRoutes.join, extra: const InPersonLink(_link));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(bridge.argValues<bool>(BridgeMethod.openContactAddress, 'inPerson'),
        [true]);
  });

  testWidgets('a pasted contact link opens a request to the owner by name',
      (tester) async {
    bridge.contactOpenResult =
        ContactOpenResult(request: _request(incoming: false));
    await pumpAt(tester, AppRoutes.join);

    await tester.enterText(find.byType(TextField), _link);
    await tester.pump();
    expect(find.text(strings(tester).onboardJoinDetectContact), findsOneWidget);
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(bridge.argValues<bool>(BridgeMethod.openContactAddress, 'inPerson'),
        [false]);
    expect(find.byType(ContactRequestScreen), findsOneWidget);
    expect(find.descendant(of: find.byType(AppBar), matching: find.text('Аня')),
        findsOneWidget);
    expect(onScreen(find.text(strings(tester).contactRequestSending('Аня'))),
        findsOneWidget);

    await tester.enterText(onScreen(find.byType(TextField)), 'Привет');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.sendContactRequestText), 1);
    expect(onScreen(find.text('Привет')), findsOneWidget);
  });

  testWidgets('a link that already became a chat opens that chat',
      (tester) async {
    gateway.conversations.seedSessions([
      fakeSession(
          sessionId: 'chat-1',
          displayName: 'Аня',
          role: 'invitee',
          inviteUri: '',
          fingerprint: 'AABBCCDDEEFF0011')
    ]);
    bridge.contactOpenResult = const ContactOpenResult(chatSessionId: 'chat-1');
    await pumpAt(tester, AppRoutes.join);

    await connect(tester, _link);

    expect(find.byType(DmScreen), findsOneWidget);
  });

  testWidgets('opening one\'s own address is refused with a clear error',
      (tester) async {
    bridge.failAlways(BridgeMethod.openContactAddress,
        error: const ContactAddressFailure(
            kind: ContactAddressErrorKind.ownAddress, message: 'own address'));
    await pumpAt(tester, AppRoutes.join);

    await connect(tester, _link);

    expect(find.text(strings(tester).contactErrorOwnAddress), findsOneWidget);
    expect(find.byType(InvitePasteScreen), findsOneWidget);
  });

  testWidgets('the owner finds a request in the chat list and accepts it',
      (tester) async {
    bridge.seedContactRequests([
      _request(
          incoming: true,
          status: ContactRequestStatus.pending,
          texts: ['Привет, это Боря'])
    ]);
    await pumpAt(tester, AppRoutes.sessions);
    expect(find.byType(SessionsScreen), findsOneWidget);
    expect(find.text(strings(tester).chatListRequests), findsOneWidget);

    await tester.tap(find.text('Привет, это Боря'));
    await tester.pumpAndSettle();
    expect(find.byType(ContactRequestScreen), findsOneWidget);
    await tester.tap(find.text(strings(tester).contactRequestAccept));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.acceptContactRequest), 1);
    expect(find.text(strings(tester).contactRequestAccepting('Аня')),
        findsWidgets);
  });

  testWidgets(
      'the opener\'s request that became a chat opens it, then is dismissed',
      (tester) async {
    const delivered = ContactRequestStatus.delivered;
    bridge.seedContactRequests([_request(incoming: false, status: delivered)]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final requests = ProviderScope.containerOf(
            tester.element(find.byType(ContactRequestScreen)))
        .read(contactRequestsProvider.notifier);

    // The poll after the join names the chat until the app dismisses it.
    gateway.conversations.seedSessions([
      fakeSession(
          sessionId: 'chat-r1',
          displayName: 'Аня',
          role: 'invitee',
          inviteUri: '',
          fingerprint: 'AABBCCDDEEFF0011')
    ]);
    bridge.seedContactRequests(
        [_request(incoming: false, status: delivered, chat: 'chat-r1')]);
    await requests.refresh(background: true);
    await tester.pumpAndSettle();

    expect(find.byType(DmScreen), findsOneWidget);
    expect(find.byType(ChatPaneWelcome), findsNothing);
    expect(bridge.countOf(BridgeMethod.dismissJoinedContactRequest), 1);
    expect(bridge.contactRequests, isEmpty);
  });

  testWidgets('the opener\'s own texts read clearly on their bubble',
      (tester) async {
    bridge.seedContactRequests([
      _request(incoming: false, texts: ['здарова'])
    ]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));

    final text = onScreen(find.text('здарова'));
    final ink = tester.renderObject<RenderParagraph>(text).text.style!.color!;
    final bubble = tester.widget<Container>(
        find.ancestor(of: text, matching: find.byType(Container)).first);
    final fill = (bubble.decoration! as BoxDecoration).color!;
    expect(contrastRatio(ink, fill), greaterThanOrEqualTo(4.5));
  });

  testWidgets('the opener\'s request turns delivered once the owner has it',
      (tester) async {
    bridge.seedContactRequests([_request(incoming: false)]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final l = strings(tester);
    final sending = find.text(l.contactRequestSending('Аня'));
    expect(onScreen(sending), findsOneWidget);
    expect(sending, findsNWidgets(2), reason: 'the chat list row too');

    bridge.seedContactRequests(
        [_request(incoming: false, status: ContactRequestStatus.delivered)]);
    await ProviderScope.containerOf(
            tester.element(find.byType(ContactRequestScreen)))
        .read(contactRequestsProvider.notifier)
        .refresh(background: true);
    await tester.pumpAndSettle();

    expect(onScreen(find.text(l.contactRequestDelivered)), findsOneWidget);
    expect(find.text(l.contactRequestDelivered), findsNWidgets(2));
    expect(sending, findsNothing);
  });

  group('My address', () {
    Future<void> pumpCreateStep(WidgetTester tester) =>
        pumpScreen(tester, Scaffold(body: ChatCreateStep(onOpened: (_) {})),
            overrides: [
              bridgeFacadeProvider.overrideWithValue(bridge),
              gatewayProvider.overrideWithValue(gateway),
            ]);

    testWidgets('shows the lasting link beside one-time invitations',
        (tester) async {
      bridge.contactLink = _link;
      await pumpCreateStep(tester);

      expect(find.text(_link), findsOneWidget);
      expect(find.text(strings(tester).contactAddressCopy), findsOneWidget);
    });

    testWidgets('an unavailable address leaves invitations working',
        (tester) async {
      bridge.failAlways(BridgeMethod.ensureContactAddress,
          error: const ContactAddressFailure(
              kind: ContactAddressErrorKind.unavailable,
              message: 'unavailable'));
      await pumpCreateStep(tester);

      expect(
          find.text(strings(tester).contactErrorUnavailable), findsOneWidget);
      final create =
          find.widgetWithText(FilledButton, strings(tester).onboardChatCreate);
      expect(tester.widget<FilledButton>(create).onPressed, isNotNull);
    });
  });
}
