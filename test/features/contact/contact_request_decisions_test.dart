// The owner's decisions on a message request (ADR 0056) through the app's
// real routes: the request's mark in the chat list, the panel that replaces
// the composer, where each decision leads, and the notification.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/features/contact/contact_request_screen.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/routing/mosh_shell.dart' show ChatPaneWelcome;
import 'package:mosh/src/rust/contact_address/snapshot.dart';
import 'package:mosh/src/state/contact_request_alerts_provider.dart';
import 'package:mosh/src/state/contact_requests_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';
import 'package:mosh/src/state/locale_provider.dart';
import 'package:mosh/src/state/notifications_provider.dart';
import 'package:mosh/src/state/window_focus_provider.dart';
import '../../support/gateway_snapshots.dart';
import '../../support/pump_route.dart';
import '../../support/recording_notifications.dart';
import '../../support/scriptable_bridge.dart';
import '../../support/scriptable_gateway.dart';

ContactRequestSnapshot _incoming(String id,
        {ContactRequestStatus status = ContactRequestStatus.pending,
        String? chat}) =>
    ContactRequestSnapshot(
      requestId: id,
      incoming: true,
      name: 'Боря',
      status: status,
      messages: [
        ContactRequestMessage(
            messageId: 'm-$id',
            body: 'Привет, это Боря',
            sentAtMs: BigInt.one,
            own: false),
      ],
      createdMs: BigInt.zero,
      chatSessionId: chat,
    );

ContactRequestSnapshot _outgoing(String id, {String? chat}) =>
    ContactRequestSnapshot(
      requestId: id,
      incoming: false,
      name: 'Аня',
      status: ContactRequestStatus.delivered,
      messages: const [],
      createdMs: BigInt.zero,
      chatSessionId: chat,
    );

/// The app set to Russian, whatever the locale of the machine running it.
class _Russian extends LocaleNotifier {
  @override
  Locale? build() => const Locale('ru');
}

void main() {
  late ScriptableGateway gateway;
  late ScriptableBridge bridge;

  setUp(() {
    gateway = ScriptableGateway();
    bridge = ScriptableBridge(conversations: gateway.conversations);
  });

  Future<void> pumpAt(WidgetTester tester, String location) {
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

  Finder onScreen(Finder finder) =>
      find.descendant(of: find.byType(ContactRequestScreen), matching: finder);

  /// The poll that follows the opener joining, or any other change.
  Future<void> poll(WidgetTester tester) async {
    await ProviderScope.containerOf(
            tester.element(find.byType(ContactRequestScreen)))
        .read(contactRequestsProvider.notifier)
        .refresh();
    await tester.pumpAndSettle();
  }

  testWidgets('a request with no texts yet says what it is in the chat list',
      (tester) async {
    final quiet = _incoming('r1');
    bridge.seedContactRequests([
      ContactRequestSnapshot(
          requestId: quiet.requestId,
          incoming: true,
          name: quiet.name,
          status: quiet.status,
          messages: const [],
          createdMs: quiet.createdMs)
    ]);
    await pumpAt(tester, AppRoutes.sessions);

    expect(find.text(strings(tester).contactRequestPreview), findsOneWidget);
  });

  testWidgets('the panel replaces the composer and Delete leaves for the list',
      (tester) async {
    bridge.seedContactRequests([_incoming('r1')]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final l = strings(tester);

    expect(onScreen(find.text('Привет, это Боря')), findsOneWidget);
    expect(onScreen(find.byType(TextField)), findsNothing);
    expect(onScreen(find.text(l.contactRequestAccept)), findsOneWidget);
    await tester.tap(onScreen(find.text(l.contactRequestDelete)));
    await tester.pumpAndSettle();

    expect(bridge.countOf(BridgeMethod.deleteContactRequest), 1);
    expect(find.byType(ContactRequestScreen), findsNothing);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  testWidgets('Block asks first and only a confirmation blocks',
      (tester) async {
    bridge.seedContactRequests([_incoming('r1')]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final l = strings(tester);

    await tester.tap(onScreen(find.text(l.contactRequestBlock)));
    await tester.pumpAndSettle();
    expect(find.text(l.contactRequestBlockBody('Боря')), findsOneWidget);
    await tester.tap(find.text(l.dialogCancel));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.blockContactRequest), 0);
    expect(find.byType(ContactRequestScreen), findsOneWidget);

    await tester.tap(onScreen(find.text(l.contactRequestBlock)));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, l.contactRequestBlock));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.blockContactRequest), 1);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  testWidgets('an accepted request opens its chat once the opener joins',
      (tester) async {
    bridge.seedContactRequests([_incoming('r1')]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    await tester.tap(onScreen(find.text(strings(tester).contactRequestAccept)));
    await tester.pumpAndSettle();
    expect(find.byType(ContactRequestScreen), findsOneWidget);

    gateway.conversations.seedSessions([
      fakeSession(
          sessionId: 'chat-r1',
          displayName: 'Боря',
          role: 'inviter',
          inviteUri: '',
          fingerprint: 'AABBCCDDEEFF0011')
    ]);
    bridge.contactRequests.clear();
    await poll(tester);

    expect(find.byType(DmScreen), findsOneWidget);
  });

  testWidgets('a request admitted through another device leaves for the list',
      (tester) async {
    bridge.seedContactRequests(
        [_incoming('r1', status: ContactRequestStatus.accepting, chat: 'own')]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));

    // A linked device admitted the opener, so this device's invitation
    // was withdrawn and never became a chat here.
    bridge.contactRequests.clear();
    await poll(tester);

    expect(find.byType(DmScreen), findsNothing);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  testWidgets('a Delete that failed does not keep an accepted chat closed',
      (tester) async {
    bridge.seedContactRequests([_incoming('r1')]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final l = strings(tester);
    bridge.failNext(BridgeMethod.deleteContactRequest);
    await tester.tap(onScreen(find.text(l.contactRequestDelete)));
    await tester.pumpAndSettle();
    await tester.tap(onScreen(find.text(l.contactRequestAccept)));
    await tester.pumpAndSettle();

    gateway.conversations.seedSessions([
      fakeSession(
          sessionId: 'chat-r1',
          displayName: 'Боря',
          role: 'inviter',
          inviteUri: '',
          fingerprint: 'AABBCCDDEEFF0011')
    ]);
    bridge.contactRequests.clear();
    await poll(tester);

    expect(find.byType(DmScreen), findsOneWidget);
  });

  testWidgets('an accepted request that is deleted does not open its chat',
      (tester) async {
    bridge.seedContactRequests([
      _incoming('r1', status: ContactRequestStatus.accepting, chat: 'chat-r1')
    ]);
    await pumpAt(tester, AppRoutes.requestFor('r1'));
    final l = strings(tester);
    expect(onScreen(find.text(l.contactRequestAccept)), findsNothing);

    await tester.tap(onScreen(find.text(l.contactRequestDelete)));
    await tester.pumpAndSettle();

    expect(find.byType(DmScreen), findsNothing);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  testWidgets('the opener withdraws its request only after confirming',
      (tester) async {
    bridge.seedContactRequests([_outgoing('out')]);
    await pumpAt(tester, AppRoutes.requestFor('out'));
    final l = strings(tester);

    await tester.tap(onScreen(find.text(l.contactRequestWithdraw)));
    await tester.pumpAndSettle();
    expect(find.text(l.contactRequestWithdrawBody), findsOneWidget);
    await tester.tap(find.text(l.dialogCancel));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.deleteContactRequest), 0);
    expect(find.byType(ContactRequestScreen), findsOneWidget);

    await tester.tap(onScreen(find.text(l.contactRequestWithdraw)));
    await tester.pumpAndSettle();
    await tester
        .tap(find.widgetWithText(FilledButton, l.contactRequestWithdraw));
    await tester.pumpAndSettle();
    expect(bridge.countOf(BridgeMethod.deleteContactRequest), 1);
    expect(find.byType(ContactRequestScreen), findsNothing);
    expect(find.byType(ChatPaneWelcome), findsOneWidget);
  });

  group('a sent request that became a chat', () {
    setUp(() => gateway.conversations.seedSessions([
          fakeSession(
              sessionId: 'chat-out',
              displayName: 'Аня',
              role: 'invitee',
              inviteUri: '',
              fingerprint: 'AABBCCDDEEFF0011')
        ]));

    testWidgets('a screen opened on it goes straight to the chat',
        (tester) async {
      bridge.seedContactRequests([_outgoing('out', chat: 'chat-out')]);
      await pumpAt(tester, AppRoutes.requestFor('out'));

      expect(find.byType(DmScreen), findsOneWidget);
      expect(bridge.countOf(BridgeMethod.dismissJoinedContactRequest), 1);
    });

    testWidgets('opens the chat from the list and is then dismissed',
        (tester) async {
      bridge.seedContactRequests([_outgoing('out', chat: 'chat-out')]);
      await pumpAt(tester, AppRoutes.sessions);

      await tester.tap(find.text(strings(tester).contactRequestJoined));
      await tester.pumpAndSettle();

      expect(find.byType(DmScreen), findsOneWidget);
      expect(bridge.countOf(BridgeMethod.dismissJoinedContactRequest), 1);
    });
  });

  group('the request notification', () {
    ProviderContainer alerts(RecordingNotifications plugin,
            {required bool focused,
            Future<bool>? ready,
            AndroidWaitingOwner? waiting}) =>
        ProviderContainer(overrides: [
          bridgeFacadeProvider.overrideWithValue(bridge),
          androidWaitingOwnerProvider.overrideWithValue(waiting),
          localeProvider.overrideWith(_Russian.new),
          windowFocusProvider.overrideWithValue(() async => focused),
          flutterLocalNotificationsPluginProvider.overrideWithValue(plugin),
          notificationsReadyProvider.overrideWith((_) => ready ?? true),
        ]);

    Future<void> arrive(ProviderContainer container, String id) async {
      bridge.seedContactRequests([_incoming(id)]);
      await container.read(contactRequestsProvider.notifier).refresh();
      // The notification is raised off the refresh; let it finish.
      await pumpEventQueue();
    }

    test('says only that a request came, never who or what', () async {
      final plugin = RecordingNotifications();
      bridge.seedContactRequests([_incoming('kept')]);
      final container = alerts(plugin, focused: false);
      addTearDown(container.dispose);
      container.read(contactRequestAlertsProvider);
      await container.read(contactRequestsProvider.future);
      expect(plugin.shows, isEmpty, reason: 'a kept request is not news');

      await arrive(container, 'r2');

      final shown = plugin.shows.single;
      expect(shown.title, 'Mosh');
      expect(shown.body, 'Новый запрос на переписку');
    });

    test('a request that came while notifications started is shown after',
        () async {
      final plugin = RecordingNotifications();
      final ready = Completer<bool>();
      final container = alerts(plugin, focused: false, ready: ready.future);
      addTearDown(container.dispose);
      container.read(contactRequestAlertsProvider);
      await container.read(contactRequestsProvider.future);

      await arrive(container, 'r2');
      expect(plugin.shows, isEmpty);
      ready.complete(true);
      await pumpEventQueue();

      expect(plugin.shows, hasLength(1));
    });

    // Android's background publisher announced it already (MOSH-168): a
    // resume behind the app lock must not announce it twice.
    test('leaves Android to its background publisher', () async {
      final plugin = RecordingNotifications();
      final platform = AndroidWaitingPlatform();
      addTearDown(platform.dispose);
      final waiting = _AttachedWaiting(platform);
      addTearDown(waiting.dispose);
      final container = alerts(plugin, focused: false, waiting: waiting);
      addTearDown(container.dispose);
      container.read(contactRequestAlertsProvider);
      await container.read(contactRequestsProvider.future);

      await arrive(container, 'r2');

      expect(plugin.shows, isEmpty);
    });

    test('stays quiet while the window is in front', () async {
      final plugin = RecordingNotifications();
      final container = alerts(plugin, focused: true);
      addTearDown(container.dispose);
      container.read(contactRequestAlertsProvider);
      await container.read(contactRequestsProvider.future);

      await arrive(container, 'r2');

      expect(plugin.shows, isEmpty);
    });
  });
}

/// Android with background delivery attached, without its native channel.
class _AttachedWaiting extends AndroidWaitingOwner {
  _AttachedWaiting(AndroidWaitingPlatform platform)
      : super(platform, BackgroundCommands());

  @override
  bool get attached => true;
}
