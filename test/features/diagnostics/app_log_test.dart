// Flutter's transitions and failures reach the core's field log, and a
// broken log never breaks the caller.
import 'dart:ui' show ErrorCallback, PlatformDispatcher;

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/diagnostics/app_log.dart';

void main() {
  final written = <(AppLogLevel, String)>[];
  late FlutterExceptionHandler? framework;
  late ErrorCallback? platform;

  setUp(() {
    written.clear();
    framework = FlutterError.onError;
    platform = PlatformDispatcher.instance.onError;
    attachAppLog((level, message) async => written.add((level, message)));
  });
  tearDown(() {
    FlutterError.onError = framework;
    PlatformDispatcher.instance.onError = platform;
  });

  test('a line reaches the field log', () {
    appLog(AppLogLevel.warn, 'chat list layout not saved');

    expect(written, [(AppLogLevel.warn, 'chat list layout not saved')]);
  });

  test('a log that fails to write does not fail the caller', () async {
    attachAppLog((_, __) => throw StateError('no bridge'));
    appLog(AppLogLevel.error, 'anything');
    attachAppLog((_, __) async => throw StateError('no bridge'));
    appLog(AppLogLevel.error, 'anything');
    await pumpEventQueue();
  });

  test('framework and uncaught errors are logged, then handled as before', () {
    final presented = <FlutterErrorDetails>[];
    FlutterError.onError = presented.add;
    PlatformDispatcher.instance.onError = (_, __) => true;
    logUncaughtErrors();

    FlutterError.onError!(
        FlutterErrorDetails(exception: StateError('layout\nsecond line')));
    final handled = PlatformDispatcher.instance.onError!(
        const FormatException('bad json'), StackTrace.empty);

    expect(written.map((line) => line.$2), [
      'flutter error: StateError: Bad state: layout',
      'uncaught error: FormatException: FormatException: bad json',
    ]);
    expect(written.every((line) => line.$1 == AppLogLevel.error), isTrue);
    expect(presented, hasLength(1), reason: 'the earlier handler still runs');
    expect(handled, isTrue);
  });
}
