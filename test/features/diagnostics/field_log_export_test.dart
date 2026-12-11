// The exported field log is what leaves the device, so it carries labels
// where the log on disk carries addresses, onions, ids, keys and names.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/diagnostics/field_log_export.dart';

import '../../support/scriptable_bridge.dart';

const _account =
    '9f2c4e1a7b3d5f60819a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f70';
const _node =
    '1c2d3e4f5061728394a5b6c7d8e9f0a1b2c3d4e5f60718293a4b5c6d7e8f9012';
const _onion = 'vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd.onion';
const _rendezvous =
    'a1b2c3d4e5f6a7b8.00112233445566778899aabbccddeeff.8899aabbccddeeff00112233';
const _callId = '4f1b2c3d-5e6f-4a7b-8c9d-0e1f2a3b4c5d';
const _key = 'A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8S9t0U1v2W3x4';
const _route = 'contact-0f1e2d3c4b5a69788796a5b4c3d2e1f0';
const _pushCall = '6A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D';

const _rotated = [
  '2026-12-11T15:00:01Z info connect $_account connect_peer requested for $_node',
  '2026-12-11T15:00:02Z warn connect $_account dial 203.0.113.7:4001 failed '
      'via /ip4/198.51.100.2/udp/4001/quic and [2001:db8::1]:4001',
];
const _live = [
  '2026-12-11T15:00:03Z info call $_account native media: route=Relayed; '
      'ice=Connected; input=Olga\'s AirPods; output=default; metrics={}',
  '2026-12-11T15:00:04Z warn room $_account could not reach $_onion',
  '2026-12-11T15:00:05Z info call $_callId rendezvous $_rendezvous key $_key',
  '2026-12-11T15:00:06Z info call $_account dialing $_node at 12:34:56',
  '2026-12-11T15:00:07Z info network $_route onion link open',
  '2026-12-11T15:00:08Z info app ios VoIP push for call $_pushCall',
  '2026-12-11T15:00:09Z warn network tor tor failed: no route to 192.0.2.9',
  '2026-12-11T15:00:10Z warn app flutter chat list layout not saved: '
      'FileSystemException: Cannot open file, path = '
      "'/home/olga/.local/share/mosh/rail.json'",
];

void main() {
  late Directory dir;

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('mosh-field-log-');
  });
  tearDown(() => dir.delete(recursive: true));

  Future<String> file(String name, List<String> lines) async =>
      (await File('${dir.path}/$name').writeAsString('${lines.join('\n')}\n'))
          .path;

  Future<String> export() async {
    final bridge = ScriptableBridge()
      ..seedLogFiles([
        await file('mosh.log', _live),
        await file('mosh.log.1', _rotated),
      ]);
    final exported = await exportFieldLog(bridge, dir, name: 'export.txt');
    return exported!.readAsString();
  }

  test('the export joins the rotated files oldest first', () async {
    final lines = (await export()).trimRight().split('\n');

    expect(lines, hasLength(_rotated.length + _live.length));
    expect(lines.first, startsWith('2026-12-11T15:00:01Z info connect'));
    expect(lines.last, startsWith('2026-12-11T15:00:10Z warn app flutter'));
  });

  test('no address, onion, id, key or device name leaves raw', () async {
    final text = await export();

    for (final raw in [
      _account,
      _node,
      _onion,
      _rendezvous,
      _callId,
      _key,
      '203.0.113.7',
      '198.51.100.2',
      '2001:db8::1',
      'Olga',
      _route.substring('contact-'.length),
      _pushCall,
      '192.0.2.9',
      'olga',
    ]) {
      expect(text, isNot(contains(raw)), reason: raw);
    }
    expect(text, contains('output=default;'), reason: 'no name to hide');
    expect(text, contains('at 12:34:56'), reason: 'a clock is not an address');
    expect(text, contains('connect_peer requested for <id:'));
  });

  test('one id keeps one label within an export and none across', () async {
    final first = await export();
    final labels = RegExp(r'<id:[0-9a-f]{8}>').allMatches(first);
    final node = _labelBefore(first, ' at 12:34:56');

    expect(first, contains('requested for $node'), reason: 'same node');
    expect(labels.map((m) => m[0]).toSet().length, greaterThan(1),
        reason: 'different ids keep different labels');
    expect(await export(), isNot(contains(node)),
        reason: 'each export draws its own salt');
  });
}

/// The label right before [suffix] in [text].
String _labelBefore(String text, String suffix) {
  final match =
      RegExp('(<id:[0-9a-f]{8}>)${RegExp.escape(suffix)}').firstMatch(text);
  return match![1]!;
}
