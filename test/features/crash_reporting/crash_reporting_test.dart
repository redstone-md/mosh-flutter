// Opt-in crash reporting (ADR 0035): the SDK starts only with consent and a
// build DSN, and an opt-out stops it before forgetting the consent.
import 'dart:async' show Completer;
import 'dart:io' show File;

import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/crash_reporting/crash_reporting.dart';

import '../../support/scriptable_bridge.dart';

/// A Rust panic as the Rust SDK writes it.
final _panic = File('test/fixtures/rust_panic_event.json').readAsStringSync();

class _Sdk {
  final List<String> events = [];

  CrashReporting reporting(ScriptableBridge bridge, {String dsn = 'dsn'}) =>
      CrashReporting(
        bridge: bridge,
        dsn: dsn,
        start: (dsn, salt) async => events.add('start $salt'),
        stop: () async => events.add('stop'),
        capture: (event) =>
            events.add('capture ${event.exceptions!.single.type}'),
      );
}

void main() {
  group('CrashReporting', () {
    group('resume', () {
      test('an install that never opted in', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge();
        await sdk.reporting(bridge).resume();
        expect(sdk.events, isEmpty, reason: 'off by default');
        expect(bridge.callsTo(BridgeMethod.stopEventCapture), isNotEmpty,
            reason: 'failures held until the consent was read are dropped');
      });

      test('an opted-in install', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        await sdk.reporting(bridge).resume();
        expect(sdk.events, ['start s1']);
      });

      test('a build without a DSN, even with consent', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        final reporting = sdk.reporting(bridge, dsn: '');
        await reporting.resume();
        expect(reporting.available, isFalse);
        expect(sdk.events, isEmpty);
        expect(bridge.callsTo(BridgeMethod.stopEventCapture), isNotEmpty);
      });

      test('an unreadable consent', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()
          ..failNext(BridgeMethod.crashReportingSalt);
        await sdk.reporting(bridge).resume();
        expect(sdk.events, isEmpty);
        expect(bridge.callsTo(BridgeMethod.stopEventCapture), isNotEmpty,
            reason: 'the failures Rust held are still dropped');
      });
    });

    group('setEnabled', () {
      test('on', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge();
        await sdk.reporting(bridge).setEnabled(true);
        expect(sdk.events, ['start scripted-salt']);
        expect(await bridge.crashReportingSalt(), 'scripted-salt',
            reason: 'the consent is recorded');
      });

      test('on, with the SDK failing to start', () async {
        final bridge = ScriptableBridge();
        final reporting = CrashReporting(
          bridge: bridge,
          dsn: 'dsn',
          start: (dsn, salt) async => throw StateError('sdk down'),
          stop: () async {},
        );
        await expectLater(reporting.setEnabled(true), throwsStateError);
        expect(await bridge.crashReportingSalt(), isNull,
            reason: 'a switch shown off must not report on the next launch');
      });

      test('off', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        await sdk.reporting(bridge).setEnabled(false);
        expect(sdk.events, ['stop']);
        expect(await bridge.crashReportingSalt(), isNull);
      });

      test('off during a slow launch start', () async {
        final starting = Completer<void>();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        final reporting = CrashReporting(
          bridge: bridge,
          dsn: 'dsn',
          start: (_, __) => starting.future,
          stop: () async {},
        );
        final launch = reporting.resume();
        final off = reporting.setEnabled(false);
        await pumpEventQueue();
        starting.complete();
        await Future.wait([launch, off]);

        final capture = [
          for (final call in bridge.calls)
            if (call.method == BridgeMethod.startEventCapture ||
                call.method == BridgeMethod.stopEventCapture)
              call.method,
        ];
        expect(capture.last, BridgeMethod.stopEventCapture,
            reason: 'the late launch start must not reinstall capture');
        expect(await bridge.crashReportingSalt(), isNull);
      });
    });

    group('Rust events', () {
      test('a panic while on', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        final reporting = sdk.reporting(bridge);
        await reporting.resume();
        addTearDown(() => reporting.setEnabled(false));
        bridge.rustEvents.add(_panic);
        await pumpEventQueue();
        expect(sdk.events, ['start s1', 'capture panic']);
      });

      test('a panic after opt-out', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        final reporting = sdk.reporting(bridge);
        await reporting.resume();
        await reporting.setEnabled(false);
        bridge.rustEvents.add(_panic);
        await pumpEventQueue();
        expect(sdk.events, ['start s1', 'stop']);
        expect(bridge.callsTo(BridgeMethod.stopEventCapture), isNotEmpty);
      });

      test('a malformed event before a panic', () async {
        final sdk = _Sdk();
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        final reporting = sdk.reporting(bridge);
        await reporting.resume();
        addTearDown(() => reporting.setEnabled(false));
        bridge.rustEvents.add('{invalid');
        bridge.rustEvents.add(_panic);
        await pumpEventQueue();
        expect(sdk.events, ['start s1', 'capture panic']);
      });

      test('a capture that fails asynchronously, then one that succeeds',
          () async {
        final bridge = ScriptableBridge()..seedCrashReportingSalt('s1');
        var attempts = 0;
        final reporting = CrashReporting(
          bridge: bridge,
          dsn: 'dsn',
          start: (_, __) async {},
          stop: () async {},
          capture: (_) async {
            if (++attempts == 1) throw StateError('capture unavailable');
          },
        );
        await reporting.resume();
        addTearDown(() => reporting.setEnabled(false));
        bridge.rustEvents.add(_panic);
        await pumpEventQueue();
        bridge.rustEvents.add(_panic);
        await pumpEventQueue();
        expect(attempts, 2);
      });
    });
  });

  group('rustEventFromJson', () {
    test('a Rust failure with a plain message', () {
      final event = rustEventFromJson(
          '{"event_id":"0123456789abcdef0123456789abcdef",'
          '"timestamp":1700000000.5,"message":"startup: shared resources"}');
      expect(event.message?.formatted, 'startup: shared resources');
    });
  });
}
