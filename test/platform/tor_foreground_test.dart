import 'package:fake_async/fake_async.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/features/background/background_commands.dart';
import 'package:mosh/src/features/voice_call/system_call_mirror.dart'
    show SystemCallKind;
import 'package:mosh/src/platform/android_waiting_platform.dart';
import 'package:mosh/src/platform/ios_system_calls.dart';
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

  // A VoIP push wakes an iPhone in the background, where its anonymous
  // call's signalling needs Tor until the call ends.
  test('an iPhone runs Tor on screen and for a pushed call until it ends',
      () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    const calls = MethodChannel('app.mosh/system-calls');
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(calls, (_) async => null);
    addTearDown(() =>
        binding.defaultBinaryMessenger.setMockMethodCallHandler(calls, null));
    Future<void> runnerSays(String method) =>
        binding.defaultBinaryMessenger.handlePlatformMessage(
            calls.name,
            const StandardMethodCodec()
                .encodeMethodCall(MethodCall(method, {'call': 'c1'})),
            (_) {});
    final bridge = ScriptableBridge();
    final container = ProviderContainer(overrides: [
      iosSystemCallsProvider.overrideWithValue(IosSystemCalls()),
      bridgeFacadeProvider.overrideWithValue(bridge),
      // The calls' own say on Tor, without the grace after leaving.
      torBackgroundGraceProvider.overrideWithValue(Duration.zero),
    ]);
    addTearDown(container.dispose);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    container.listen(torForegroundProvider, (_, __) {});

    binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await runnerSays('woken');
    await runnerSays('end');
    await runnerSays('woken');
    await runnerSays('slept');

    expect(bridge.argValues<bool>(BridgeMethod.setTorAllowed, 'allowed'),
        [true, false, true, false, true, false]);
  });

  // CallKit keeps an iPhone running through any call it shows, so the
  // call's signalling keeps Tor in the background until the call ends.
  test('an iPhone keeps Tor through a call it placed or answered on screen',
      () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    const channel = MethodChannel('app.mosh/system-calls');
    binding.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (_) async => null);
    addTearDown(() =>
        binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null));
    final calls = IosSystemCalls();
    final bridge = ScriptableBridge();
    final container = ProviderContainer(overrides: [
      iosSystemCallsProvider.overrideWithValue(calls),
      bridgeFacadeProvider.overrideWithValue(bridge),
      // The calls' own say on Tor, without the grace after leaving.
      torBackgroundGraceProvider.overrideWithValue(Duration.zero),
    ]);
    addTearDown(container.dispose);
    Future<void> runnerSays(String method) =>
        binding.defaultBinaryMessenger.handlePlatformMessage(
            channel.name,
            const StandardMethodCodec()
                .encodeMethodCall(MethodCall(method, {'call': 'in'})),
            (_) {});
    List<bool> allowed() =>
        bridge.argValues<bool>(BridgeMethod.setTorAllowed, 'allowed');
    void background() => [
          AppLifecycleState.inactive,
          AppLifecycleState.hidden,
          AppLifecycleState.paused
        ].forEach(binding.handleAppLifecycleStateChanged);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    container.listen(torForegroundProvider, (_, __) {});

    await calls.show('out', SystemCallKind.outgoing, 'Bob');
    background();
    expect(allowed(), [true]);
    await calls.ended('out');
    expect(allowed(), [true, false]);

    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await calls.show('in', SystemCallKind.incoming, 'Bob');
    await calls.show('in', SystemCallKind.active, 'Bob');
    background();
    expect(allowed(), [true, false, true]);
    await runnerSays('woken');
    await runnerSays('slept');
    expect(allowed(), [true, false, true], reason: 'the shown call runs on');
    await runnerSays('end');
    expect(allowed(), [true, false, true, false]);
  });

  group('an iPhone that leaves the screen', () {
    const grace = Duration(seconds: 30);
    late ScriptableBridge bridge;
    late DateTime now;

    List<bool> allowed() =>
        bridge.argValues<bool>(BridgeMethod.setTorAllowed, 'allowed');
    void background() => [
          AppLifecycleState.inactive,
          AppLifecycleState.hidden,
          AppLifecycleState.paused
        ].forEach(binding.handleAppLifecycleStateChanged);
    void foreground() => [
          AppLifecycleState.hidden,
          AppLifecycleState.inactive,
          AppLifecycleState.resumed
        ].forEach(binding.handleAppLifecycleStateChanged);

    /// Runs `body` on an iPhone whose timers and clock the test moves.
    void onPhone(void Function(FakeAsync async) body) {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      bridge = ScriptableBridge();
      now = DateTime(2026, 12, 14, 19, 40);
      fakeAsync((async) {
        final container = ProviderContainer(overrides: [
          iosSystemCallsProvider.overrideWithValue(null),
          bridgeFacadeProvider.overrideWithValue(bridge),
          torBackgroundGraceProvider.overrideWithValue(grace),
          torClockProvider.overrideWithValue(() => now),
        ]);
        binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
        container.listen(torForegroundProvider, (_, __) {});
        body(async);
        container.dispose();
      });
    }

    /// Time passes with the process running, so timers fire.
    void awake(FakeAsync async, Duration time) {
      now = now.add(time);
      async.elapse(time);
    }

    // Regression: a user who switched apps for a few seconds came back to
    // a Tor that was stopped and had to start anew, so a contact never
    // reached the phone's onion service in the time Mosh stayed open.
    test('keeps Tor when it comes back within the grace', () {
      onPhone((async) {
        background();
        awake(async, const Duration(seconds: 10));
        foreground();
        awake(async, grace * 2);

        expect(allowed(), [true]);
      });
    });

    test('stops Tor once the grace is over', () {
      onPhone((async) {
        background();
        awake(async, grace - const Duration(seconds: 1));
        expect(allowed(), [true]);

        awake(async, const Duration(seconds: 1));
        expect(allowed(), [true, false]);

        foreground();
        expect(allowed(), [true, false, true]);
      });
    });

    // iOS suspends the process, so the grace timer never runs: the clock
    // says how long Mosh was away.
    test('starts Tor anew after a suspension longer than the grace', () {
      onPhone((async) {
        background();
        now = now.add(const Duration(minutes: 5));
        foreground();

        expect(allowed(), [true, false, true]);
        awake(async, grace * 2);
        expect(allowed(), [true, false, true], reason: 'no timer is left');
      });
    });
  });
}
