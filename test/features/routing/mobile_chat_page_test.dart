// The mobile chat is a page over the chat list: the iOS edge swipe leaves it,
// and what the user left in it comes back.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/conversation/message_selection_bar.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/routing/app_router.dart';

import '../../support/message_builders.dart';
import '../../support/message_selection.dart';
import '../../support/scriptable_gateway.dart';
import 'shell_harness.dart';

const _phone = Size(400, 800);

Future<void> _swipeBack(WidgetTester tester) async {
  await tester.dragFrom(const Offset(4, 400), const Offset(320, 0));
  await tester.pumpAndSettle();
}

void main() {
  final ios = TargetPlatformVariant.only(TargetPlatform.iOS);

  testWidgets('an edge swipe leaves a chat opened straight from a notification',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway, physical: _phone, location: AppRoutes.dmFor('alice'));
    expect(find.byType(DmScreen), findsOneWidget);

    await _swipeBack(tester);

    expect(find.byType(SessionsScreen), findsOneWidget);
    expect(find.byType(DmScreen), findsNothing);
    expect(
        appRouter.routeInformationProvider.value.uri.path, AppRoutes.sessions);
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    expect(find.byType(DmScreen), findsOneWidget);
  }, variant: ios);

  testWidgets('an edge swipe keeps the chat while messages are selected',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([
        shellSession(sessionId: 'alice', peer: 'Alice', messages: [
          TestMessages.dm(
              fromDevice: 'peer',
              body: 'hello there',
              messageId: 'm1',
              sentAtMs: BigInt.from(1700000000000)),
        ]),
      ]);
    await pumpShellApp(tester,
        gateway: gateway, physical: _phone, location: AppRoutes.dmFor('alice'));
    await startMessageSelection(tester, 'hello there');
    expect(find.byType(MessageSelectionBar), findsOneWidget);

    await _swipeBack(tester);

    expect(find.byType(DmScreen), findsOneWidget);
    expect(find.byType(SessionsScreen), findsNothing);
  }, variant: ios);

  testWidgets('a draft waits in a mobile chat left for the list',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester, gateway: gateway, physical: _phone);
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'half a thought');

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();

    expect(find.text('half a thought'), findsOneWidget);
  });

  testWidgets('a text refused after its chat was left comes back as its draft',
      (tester) async {
    final sent = Completer<void>();
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')])
      ..respondNext(GatewayMethod.send, sent.future);
    await pumpShellApp(tester, gateway: gateway, physical: _phone);
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'refused words');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    sent.completeError(StateError('refused'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();

    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text,
        'refused words');
  });

  testWidgets('a chat and its draft survive a window crossing to phone width',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway,
        physical: const Size(1200, 900),
        location: AppRoutes.dmFor('alice'));
    await tester.enterText(find.byType(TextField).last, 'half a thought');

    for (final size in const [_phone, Size(1200, 900)]) {
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(DmScreen), findsOneWidget);
      expect(find.text('half a thought'), findsOneWidget);
    }
  });

  testWidgets('a text refused after the screen moved on waits in its own chat',
      (tester) async {
    final sent = Completer<void>();
    final gateway = ScriptableGateway()
      ..seedSessions([
        shellSession(sessionId: 'alice', peer: 'Alice'),
        shellSession(sessionId: 'bob', peer: 'Bob'),
      ])
      ..respondNext(GatewayMethod.send, sent.future);
    await pumpShellApp(tester,
        gateway: gateway,
        physical: const Size(1200, 900),
        location: AppRoutes.dmFor('alice'));
    final composer = find.byType(TextField).last;
    await tester.enterText(composer, 'for alice');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();

    appRouter.go(AppRoutes.dmFor('bob'));
    await tester.pumpAndSettle();
    sent.completeError(StateError('refused'));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(composer).controller!.text, isEmpty);

    appRouter.go(AppRoutes.dmFor('alice'));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(composer).controller!.text, 'for alice');
  });
}
