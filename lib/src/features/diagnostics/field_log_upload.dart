import 'dart:collection' show ListQueue;
import 'dart:convert' show LineSplitter, Utf8Decoder;
import 'dart:io' show Directory, File;
import 'dart:math' show min;

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:sentry_flutter/sentry_flutter.dart';

import 'package:mosh/src/features/crash_reporting/crash_reporting.dart'
    show crashReportingProvider;
import 'package:mosh/src/features/settings/app_package_info_provider.dart';
import 'package:mosh/src/state/gateway_provider.dart';

import 'field_log_export.dart';

/// Lines one upload sends at most, the newest kept: about one full log file.
const int fieldLogUploadLines = 20000;

/// Log items per envelope, as the Sentry SDK batches them.
const int _batchSize = 100;

/// The export an upload sends, apart from the shared one so the two never
/// rewrite each other; deleted once sent.
const String _uploadName = 'mosh-log-upload.txt';

/// `2026-12-11T15:00:01Z warn connect <context> <message>`
final RegExp _line = RegExp(r'^(\S+Z) (error|warn|info) ((\S+).*)$');

/// Hands one batch of log items to Sentry; true once Sentry took it.
typedef LogBatchSend = Future<bool> Function(List<SentryLog> batch);

/// Sentry did not take a batch, so the log arrived partly or not at all.
class FieldLogUploadFailed implements Exception {
  const FieldLogUploadFailed();
}

/// Sends the scrubbed export at [file] to Sentry Logs, one log item per
/// line and the newest [fieldLogUploadLines] lines at most, all under one
/// trace id, so the developers read one upload as one trace.
Future<void> uploadFieldLog(
  File file,
  LogBatchSend send, {
  Map<String, SentryAttribute> attributes = const {},
}) async {
  final lines = ListQueue<String>();
  final reading = file
      .openRead()
      .transform(const Utf8Decoder(allowMalformed: true))
      .transform(const LineSplitter());
  await for (final line in reading) {
    lines.add(line);
    if (lines.length > fieldLogUploadLines) lines.removeFirst();
  }
  final trace = SentryId.newId();
  final logs = [for (final line in lines) _logOf(line, trace, attributes)];
  for (var start = 0; start < logs.length; start += _batchSize) {
    final batch = logs.sublist(start, min(start + _batchSize, logs.length));
    if (!await send(batch)) throw const FieldLogUploadFailed();
  }
}

/// One log line as a Sentry log item: its time, its level, and the rest as
/// the body. A line of another shape (the crash output) goes whole as info.
SentryLog _logOf(
  String line,
  SentryId trace,
  Map<String, SentryAttribute> attributes,
) {
  final match = _line.firstMatch(line);
  final at = DateTime.tryParse(match?[1] ?? '');
  return SentryLog(
    timestamp: at ?? DateTime.now().toUtc(),
    traceId: trace,
    level: switch (match?[2]) {
      'error' => SentryLogLevel.error,
      'warn' => SentryLogLevel.warn,
      _ => SentryLogLevel.info,
    },
    body: match == null || at == null ? line : match[3]!,
    attributes: {
      ...attributes,
      if (match != null) 'mosh.kind': SentryAttribute.string(match[4]!),
    },
  );
}

/// A Sentry client of its own, apart from crash reporting's SDK: the send
/// needs nothing beyond the user's tap and starts no capture.
class SentryLogBatches {
  SentryLogBatches(String dsn)
      : _options = SentryOptions(dsn: dsn)
          ..sendDefaultPii = false
          ..sendClientReports = false {
    _client = SentryClient(_options);
  }

  final SentryOptions _options;
  late final SentryClient _client;

  Future<bool> send(List<SentryLog> batch) async {
    final envelope = SentryEnvelope.fromLogs(batch, _options.sdk);
    return await _client.captureEnvelope(envelope) != const SentryId.empty();
  }

  Future<void> close() async => _client.close();
}

/// Exports the scrubbed log and sends it to the developers; false while
/// the log is empty.
typedef FieldLogDelivery = Future<bool> Function();

/// The send to the developers, or `null` in a build without a Sentry DSN.
/// Only the user's confirmed tap calls it.
final fieldLogDeliveryProvider = Provider<FieldLogDelivery?>((ref) {
  final dsn = ref.watch(crashReportingProvider).dsn;
  if (dsn.isEmpty) return null;
  final bridge = ref.watch(bridgeFacadeProvider);
  final version = ref.watch(appPackageInfoProvider).value?.version;
  return () async {
    final export =
        await exportFieldLog(bridge, Directory.systemTemp, name: _uploadName);
    if (export == null) return false;
    final batches = SentryLogBatches(dsn);
    try {
      await uploadFieldLog(export, batches.send, attributes: {
        'mosh.platform': SentryAttribute.string(defaultTargetPlatform.name),
        if (version != null) 'mosh.version': SentryAttribute.string(version),
      });
    } finally {
      await batches.close();
      await export.delete();
    }
    return true;
  };
});
