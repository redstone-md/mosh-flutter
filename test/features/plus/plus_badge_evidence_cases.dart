// Pure tests for when a Mosh+ badge shows
// (lib/src/features/plus/plus_badge_evidence.dart), at a fixed clock.
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/features/plus/plus_badge_evidence.dart';
import 'package:mosh/src/rust/plus/types.dart';

const _nowMs = 1764504000000;

PlusSnapshot _own(
        {bool active = true, bool visible = true, int? endMs = _nowMs + 1}) =>
    PlusSnapshot(
      active: active,
      visible: visible,
      expiresAtMs: endMs == null ? null : BigInt.from(endMs),
      peerBadges: const [],
    );

PlusSnapshot _shared(String identity, int endMs) => PlusSnapshot(
      active: false,
      visible: false,
      peerBadges: [
        PlusPeerBadge(identity: identity, expiresAtMs: BigInt.from(endMs))
      ],
    );

void main() {
  group('plusBadgeVisible', () {
    test('no native read yet', () {
      expect(plusBadgeVisible(null, own: true, nowMs: _nowMs), false);
    });

    test('an own membership that is active, shown and unexpired', () {
      expect(plusBadgeVisible(_own(), own: true, nowMs: _nowMs), true);
    });

    test('an own membership whose end is now', () {
      expect(plusBadgeVisible(_own(endMs: _nowMs), own: true, nowMs: _nowMs),
          false);
    });

    test('an own membership that names no end', () {
      expect(
          plusBadgeVisible(_own(endMs: null), own: true, nowMs: _nowMs), false);
    });

    test('an own membership that is not active', () {
      expect(plusBadgeVisible(_own(active: false), own: true, nowMs: _nowMs),
          false);
    });

    test('an own membership its member chose to hide', () {
      expect(plusBadgeVisible(_own(visible: false), own: true, nowMs: _nowMs),
          false);
    });

    test('a badge shared for this identity, unexpired', () {
      final snapshot = _shared('dm:test', _nowMs + 1);
      expect(
          plusBadgeVisible(snapshot,
              own: false, identity: 'dm:test', nowMs: _nowMs),
          true);
    });

    test('a badge shared for this identity whose end is now', () {
      final snapshot = _shared('dm:test', _nowMs);
      expect(
          plusBadgeVisible(snapshot,
              own: false, identity: 'dm:test', nowMs: _nowMs),
          false);
    });

    test('a badge shared for another identity', () {
      final snapshot = _shared('dm:other', _nowMs + 1);
      expect(
          plusBadgeVisible(snapshot,
              own: false, identity: 'dm:test', nowMs: _nowMs),
          false);
    });

    test('a peer while only the own membership is active', () {
      expect(
          plusBadgeVisible(_own(),
              own: false, identity: 'dm:test', nowMs: _nowMs),
          false);
    });
  });
}
