import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/features/background/delivery_notice.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/state/notifications_provider.dart';

import '../../support/pump.dart';

var _revision = 0;

/// Native Android facts as the waiting channel reports them, each newer
/// than the last.
Map<String, Object?> _facts({
  bool setUp = true,
  bool notifications = true,
  bool waiting = true,
  bool push = false,
  bool exempt = true,
  bool running = true,
  String? restriction,
}) =>
    {
      'revision': ++_revision,
      'intentRevision': 1,
      'interactive': true,
      'waitingEnabled': waiting,
      'serviceRunning': waiting && running,
      'setupComplete': setUp,
      'notificationsAllowed': notifications,
      'batteryExempt': exempt,
      'pushAvailable': push,
      'restriction': restriction,
    };

DeliveryProblem? _problem(Map<String, Object?> facts) =>
    DeliveryProblem.of(AndroidWaitingState.fromMap(facts));

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  test('names what delays messages, most urgent first', () {
    expect(_problem(_facts(setUp: false, notifications: false)), isNull);
    expect(_problem(_facts(notifications: false, waiting: false)),
        DeliveryProblem.notificationsOff);
    expect(_problem(_facts(waiting: false, push: true, exempt: false)), isNull,
        reason: 'a push brings messages without waiting or the battery');
    expect(_problem(_facts(waiting: false)), DeliveryProblem.noBackground);
    expect(
        _problem(_facts(
            running: false,
            restriction: 'serviceStartRestricted',
            exempt: false)),
        DeliveryProblem.serviceStopped);
    expect(_problem(_facts(restriction: 'serviceStartRestricted')), isNull,
        reason: 'a service running again is no longer stopped');
    expect(_problem(_facts(exempt: false)), DeliveryProblem.batteryRestricted);
    expect(_problem(_facts()), isNull);
  });

  /// The chat list's notice over a channel answering `facts` until a call
  /// changes them; every call's method is recorded in `calls`.
  Future<List<String>> pumpNotice(WidgetTester tester,
      {required Map<String, Object?> Function(String method) facts,
      bool notificationsGranted = false}) async {
    final calls = <String>[];
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(AndroidWaitingPlatform.channel, (call) async {
      calls.add(call.method);
      return facts(call.method);
    });
    final platform = AndroidWaitingPlatform();
    final owner = AndroidWaitingOwner(platform, BackgroundCommands());
    addTearDown(() {
      owner.dispose();
      platform.dispose();
      binding.defaultBinaryMessenger
          .setMockMethodCallHandler(AndroidWaitingPlatform.channel, null);
    });
    await platform.refresh();
    await pumpScreen(tester, const Scaffold(body: DeliveryNotice()),
        overrides: [
          androidWaitingOwnerProvider.overrideWithValue(owner),
          notificationsReadyProvider
              .overrideWith((ref) async => notificationsGranted),
        ]);
    return calls;
  }

  testWidgets('a phone no push wakes turns waiting on in one tap',
      (tester) async {
    var waiting = false;
    final calls = await pumpNotice(tester, facts: (method) {
      if (method == 'enable') waiting = true;
      return _facts(waiting: waiting);
    });
    expect(find.text('Messages may arrive late'), findsOneWidget);

    await tester.tap(find.text('Turn on'));
    await tester.pumpAndSettle();

    expect(calls, contains('enable'));
    expect(find.text('Messages may arrive late'), findsNothing);
  });

  testWidgets('each remaining cause has its own one-tap fix', (tester) async {
    for (final (facts, label, method) in [
      (
        _facts(running: false, restriction: 'serviceStartRestricted'),
        'Restart',
        'enable'
      ),
      (_facts(exempt: false), 'Allow', 'requestBatteryExemption'),
    ]) {
      final calls = await pumpNotice(tester, facts: (_) => {...facts});
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
      expect(calls, contains(method), reason: label);
    }
  });

  // Android stops asking once the user refused twice: only its settings
  // turn notifications back on.
  testWidgets('notifications Android no longer asks for open its settings',
      (tester) async {
    final calls =
        await pumpNotice(tester, facts: (_) => _facts(notifications: false));

    await tester.tap(find.text('Allow'));
    await tester.pumpAndSettle();

    expect(calls.last, 'openNotificationSettings');
  });
}
