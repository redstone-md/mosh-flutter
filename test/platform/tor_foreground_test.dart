import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/platform/tor_foreground.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

import '../support/scriptable_bridge.dart';

Map<String, Object?> _state(int revision,
        {bool interactive = false, bool woken = false}) =>
    {
      'revision': revision,
      'intentRevision': 1,
      'interactive': interactive,
      'woken': woken,
      'waitingEnabled': true,
      'serviceRunning': true,
      'setupComplete': true,
      'notificationsAllowed': true,
      'batteryExempt': false,
    };

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const channel = AndroidWaitingPlatform.channel;

  Future<void> nativeSays(Map<String, Object?> state) =>
      binding.defaultBinaryMessenger.handlePlatformMessage(
        channel.name,
        const StandardMethodCodec()
            .encodeMethodCall(MethodCall('waitingStateChanged', state)),
        (_) {},
      );

  tearDown(() =>
      binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null));

  test('an Android phone runs Tor on screen and for a push, not in background',
      () async {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel, (_) async => _state(1, interactive: true));
    final platform = AndroidWaitingPlatform();
    final owner = AndroidWaitingOwner(platform, BackgroundCommands());
    final bridge = ScriptableBridge();
    final container = ProviderContainer(overrides: [
      androidWaitingOwnerProvider.overrideWithValue(owner),
      bridgeFacadeProvider.overrideWithValue(bridge),
    ]);
    addTearDown(() {
      container.dispose();
      owner.dispose();
      platform.dispose();
    });
    await platform.refresh();
    container.listen(torForegroundProvider, (_, __) {});

    await nativeSays(_state(2));
    await nativeSays(_state(3, woken: true));
    await nativeSays(_state(4, woken: true, interactive: true));
    await nativeSays(_state(5));

    expect(bridge.argValues<bool>(BridgeMethod.setTorAllowed, 'allowed'),
        [true, false, true, false]);
  });
}
