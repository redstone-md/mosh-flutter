import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/background_execution_mirror.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/rust/api/background/types.dart';

BackgroundStatus _mossReady({required bool delivering}) => BackgroundStatus(
      revision: BigInt.one,
      interactive: false,
      waitingEnabled: true,
      requestedMode: BackgroundMode.waiting,
      actualMode: BackgroundMode.waiting,
      reachability: BackgroundReachability.ready,
      delivering: delivering,
      attachmentCount: 1,
      currentCalls: 0,
      currentUserTransfers: 0,
      userTransfers: const [],
    );

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  // A Tor that anonymous chats need and that is down must bring their wake
  // pushes back, without the waiting notification reading "Connecting…"
  // while Moss delivers.
  test('a Tor that is down stops delivery, not the Moss label', () async {
    final sent = <Map<Object?, Object?>>[];
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(AndroidWaitingPlatform.channel, (call) async {
      if (call.method == 'setUserWork') sent.add(call.arguments as Map);
      return {
        'revision': sent.length,
        'intentRevision': 1,
        'interactive': false,
        'waitingEnabled': true,
        'serviceRunning': true,
        'setupComplete': true,
        'notificationsAllowed': true,
        'batteryExempt': true,
      };
    });
    addTearDown(() => binding.defaultBinaryMessenger
        .setMockMethodCallHandler(AndroidWaitingPlatform.channel, null));
    final platform = AndroidWaitingPlatform();
    addTearDown(platform.dispose);
    final mirror = BackgroundExecutionMirror(platform);

    await mirror.update(_mossReady(delivering: false), 1);
    await mirror.update(_mossReady(delivering: false), 1);
    await mirror.update(_mossReady(delivering: true), 1);

    expect([
      for (final facts in sent) (facts['reachability'], facts['delivering'])
    ], [
      ('ready', false),
      ('ready', true)
    ]);
  });
}
