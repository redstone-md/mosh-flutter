import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter/material.dart' show AlertDialog, Text, showDialog;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/dm_screen.dart';
import 'package:mosh/src/features/sessions/sessions_screen.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/routing/mosh_shell.dart';

import '../../support/scriptable_gateway.dart';
import 'shell_harness.dart';

/// Records the last back-ownership value the framework reported to Android.
/// With predictive back the system only routes Back into Flutter while it is
/// true; otherwise Back closes the activity.
List<bool> _recordFrameworkHandlesBack(WidgetTester tester) {
  final reported = <bool>[];
  tester.binding.defaultBinaryMessenger
      .setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'SystemNavigator.setFrameworkHandlesBack') {
      reported.add(call.arguments as bool);
    }
    return null;
  });
  addTearDown(() => tester.binding.defaultBinaryMessenger
      .setMockMethodCallHandler(SystemChannels.platform, null));
  return reported;
}

void main() {
  testWidgets('an open mobile DM keeps system Back inside the app',
      (tester) async {
    final reported = _recordFrameworkHandlesBack(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway, physical: const Size(400, 800));

    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    expect(reported.last, isTrue);

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(reported.last, isFalse);
  });

  testWidgets('system Back returns from a mobile DM to the chat list',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway, physical: const Size(400, 800));
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    expect(find.byType(DmScreen), findsOneWidget);

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    expect(find.byType(SessionsScreen), findsOneWidget);
    expect(find.byType(DmScreen), findsNothing);
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    expect(find.byType(DmScreen), findsOneWidget);
  });

  testWidgets('system Back returns from new chat to the mobile chat list',
      (tester) async {
    await pumpShellApp(tester,
        gateway: ScriptableGateway(), physical: const Size(400, 800));
    appRouter.go(AppRoutes.chat);
    await tester.pumpAndSettle();
    expect(find.byType(ChatPaneWelcome), findsOneWidget);

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    expect(find.byType(SessionsScreen), findsOneWidget);
    expect(find.byType(ChatPaneWelcome), findsNothing);
  });

  testWidgets('system Back on the mobile chat list can leave the app',
      (tester) async {
    final platformCalls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform, (call) async => platformCalls.add(call));
    addTearDown(() => tester.binding.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, null));
    await pumpShellApp(tester,
        gateway: ScriptableGateway(), physical: const Size(400, 800));

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    expect(platformCalls.where((c) => c.method == 'SystemNavigator.pop'),
        hasLength(1));
  });

  testWidgets('system Back dismisses a dialog before leaving the mobile DM',
      (tester) async {
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway, physical: const Size(400, 800));
    await tester.tap(find.text('Alice'));
    await tester.pumpAndSettle();
    showDialog<void>(
      context: tester.element(find.byType(DmScreen)),
      builder: (_) => const AlertDialog(content: Text('Dialog')),
    );
    await tester.pumpAndSettle();

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    expect(find.byType(AlertDialog), findsNothing);
    expect(find.byType(DmScreen), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.byType(SessionsScreen), findsOneWidget);
  });

  testWidgets('a new window over an open screen is told Back stays inside',
      (tester) async {
    final reported = _recordFrameworkHandlesBack(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpShellApp(tester,
        gateway: ScriptableGateway(), physical: const Size(400, 800));
    appRouter.push(AppRoutes.settings);
    await tester.pumpAndSettle();
    reported.clear();

    // The retained engine outlives its Activity; the next one starts with
    // Back unclaimed until the framework says otherwise.
    for (final state in const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pump();

    expect(reported, [true]);
  });

  testWidgets('Back stays inside a chat the app was launched into',
      (tester) async {
    final reported = _recordFrameworkHandlesBack(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final gateway = ScriptableGateway()
      ..seedSessions([shellSession(sessionId: 'alice', peer: 'Alice')]);
    await pumpShellApp(tester,
        gateway: gateway,
        physical: const Size(400, 800),
        location: AppRoutes.dmFor('alice'));

    expect(reported.last, isTrue);

    showDialog<void>(
      context: tester.element(find.byType(DmScreen)),
      builder: (_) => const AlertDialog(content: Text('Dialog')),
    );
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(reported.last, isTrue);
  });

  testWidgets('Back stays inside an open narrow settings section',
      (tester) async {
    final reported = _recordFrameworkHandlesBack(tester);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpShellApp(tester,
        gateway: ScriptableGateway(), physical: const Size(400, 800));
    appRouter.push(AppRoutes.settings);
    await tester.pumpAndSettle();
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();

    expect(reported.last, isTrue);
  });
}
