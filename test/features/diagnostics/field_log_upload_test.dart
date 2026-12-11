// What reaches Sentry Logs is the scrubbed export, one item per line, in
// batches the SDK would send, the newest lines first to stay.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sentry_flutter/sentry_flutter.dart';

import 'package:mosh/src/features/diagnostics/field_log_upload.dart';

void main() {
  late Directory dir;

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('mosh-field-log-upload-');
  });
  tearDown(() => dir.delete(recursive: true));

  Future<File> export(List<String> lines) =>
      File('${dir.path}/export.txt').writeAsString('${lines.join('\n')}\n');

  test('each line becomes a log item with its time, level and kind', () async {
    final batches = <List<SentryLog>>[];
    final file = await export([
      '2026-12-11T15:00:01Z warn connect <id:1a2b3c4d> dial <ip:5e6f7a8b> failed',
      '2026-12-11T15:00:02Z error startup app shared resources: no library',
      'fatal error: unexpected signal during runtime execution',
    ]);

    await uploadFieldLog(file, (batch) async {
      batches.add(batch);
      return true;
    }, attributes: {'mosh.version': SentryAttribute.string('0.36.0')});

    final logs = batches.single;
    expect(logs.map((log) => log.level), [
      SentryLogLevel.warn,
      SentryLogLevel.error,
      SentryLogLevel.info,
    ]);
    expect(logs.first.body, 'connect <id:1a2b3c4d> dial <ip:5e6f7a8b> failed');
    expect(logs.first.timestamp, DateTime.utc(2026, 12, 11, 15, 0, 1));
    expect(logs.first.attributes['mosh.kind']?.value, 'connect');
    expect(logs.first.attributes['mosh.version']?.value, '0.36.0');
    expect(logs.last.body,
        'fatal error: unexpected signal during runtime execution');
    expect(logs.map((log) => log.traceId).toSet(), hasLength(1),
        reason: 'one upload reads as one trace');
  });

  test('a long log goes in batches and keeps only its newest lines', () async {
    final batches = <List<SentryLog>>[];
    final lines = [
      for (var i = 0; i < fieldLogUploadLines + 50; i++)
        '2026-12-11T15:00:00Z info call dm line $i',
    ];

    await uploadFieldLog(await export(lines), (batch) async {
      batches.add(batch);
      return true;
    });

    final sent = batches.expand((batch) => batch).toList();
    expect(batches.every((batch) => batch.length <= 100), isTrue);
    expect(sent, hasLength(fieldLogUploadLines));
    expect(sent.first.body, 'call dm line 50');
    expect(sent.last.body, 'call dm line ${fieldLogUploadLines + 49}');
  });

  test('a batch Sentry did not take fails the upload', () async {
    final file = await export(['2026-12-11T15:00:00Z info call dm hello']);

    expect(
      uploadFieldLog(file, (_) async => false),
      throwsA(isA<FieldLogUploadFailed>()),
    );
  });
}
