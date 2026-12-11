import 'dart:async' show unawaited;

import 'package:flutter/foundation.dart';

import 'package:mosh/src/rust/api/diagnostics.dart' show AppLogLevel;

export 'package:mosh/src/rust/api/diagnostics.dart' show AppLogLevel;

/// Hands one line to the core's field log.
typedef AppLogWriter = Future<void> Function(AppLogLevel level, String message);

AppLogWriter? _writer;

/// Longest error text a line keeps: the first line of it says what failed.
const int _errorTextLength = 160;

/// Points [appLog] at the field log. `main` calls it once the data dir is
/// set; until then, and in tests, lines only reach `debugPrint`.
void attachAppLog(AppLogWriter writer) => _writer = writer;

/// A transition or failure on the Flutter side: printed in debug builds and
/// written into the field log, where repeats fold. Never throws.
void appLog(AppLogLevel level, String message) {
  debugPrint('mosh: $message');
  final writer = _writer;
  if (writer == null) return;
  unawaited(
      Future.sync(() => writer(level, message)).catchError((Object _) {}));
}

/// A failure named by [what], its [error] by type (see [_brief]) so the
/// line never quotes the data it failed on.
void appLogFailure(String what, Object error,
        {AppLogLevel level = AppLogLevel.warn}) =>
    appLog(level, '$what: ${_brief(error)}');

/// Framework errors and uncaught async errors go into the field log, then
/// on to the handlers set before; Sentry, when on, wraps these in turn.
void logUncaughtErrors() {
  final framework = FlutterError.onError;
  FlutterError.onError = (details) {
    appLog(AppLogLevel.error, 'flutter error: ${_brief(details.exception)}');
    (framework ?? FlutterError.presentError)(details);
  };
  final platform = PlatformDispatcher.instance.onError;
  PlatformDispatcher.instance.onError = (error, stack) {
    appLog(AppLogLevel.error, 'uncaught error: ${_brief(error)}');
    return platform?.call(error, stack) ?? false;
  };
}

/// The error's type, and for an [Error] (a bug, worded by the code that
/// threw it) the start of its first line. An exception's text can quote
/// the data it failed on, such as a message, so it goes by type alone.
String _brief(Object error) {
  if (error is! Error) return '${error.runtimeType}';
  final text = error.toString().split('\n').first;
  final kept = text.length > _errorTextLength
      ? '${text.substring(0, _errorTextLength)}…'
      : text;
  return '${error.runtimeType}: $kept';
}
