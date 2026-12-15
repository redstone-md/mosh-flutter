import 'package:sentry_flutter/sentry_flutter.dart';

import 'package:mosh/src/features/diagnostics/identifier_scrubber.dart';

class CrashReportScrubber {
  CrashReportScrubber({required this.salt})
      : _identifiers = IdentifierScrubber(salt: salt, hashAddresses: false);

  /// The install's salt from the consent file; see `crash_reporting.rs`.
  final String salt;
  final IdentifierScrubber _identifiers;

  /// Rewrites every identifying token in [text].
  String scrub(String text) => _identifiers.scrub(text);

  /// Scrubs [event] in place and returns it, as `beforeSend` expects.
  SentryEvent scrubEvent(SentryEvent event) {
    event
      ..serverName = null
      ..user = null;
    final message = event.message;
    if (message != null) {
      message
        ..formatted = scrub(message.formatted)
        ..template = _scrubOrNull(message.template)
        ..params = null;
    }
    for (final exception in event.exceptions ?? const <SentryException>[]) {
      exception.value = _scrubOrNull(exception.value);
      for (final frame
          in exception.stackTrace?.frames ?? const <SentryStackFrame>[]) {
        frame
          ..absPath = _scrubOrNull(frame.absPath)
          ..fileName = _scrubOrNull(frame.fileName)
          ..package = _scrubOrNull(frame.package);
      }
    }
    for (final image in event.debugMeta?.images ?? const <DebugImage>[]) {
      image
        ..name = _scrubOrNull(image.name)
        ..codeFile = _scrubOrNull(image.codeFile)
        ..debugFile = _scrubOrNull(image.debugFile);
    }
    return event;
  }

  String? _scrubOrNull(String? text) => text == null ? null : scrub(text);
}
