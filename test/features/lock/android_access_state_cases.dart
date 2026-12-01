import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/lock/android_access_state.dart';

/// A native record in grace, with every field set.
Map<Object?, Object?> _grace({Object? version = 1, Object? delay = 60}) => {
      'version': version,
      'delaySeconds': delay,
      'bootCount': 5,
      'deadlineElapsedMs': 61000,
      'state': 'grace',
      'revision': 3,
      'shieldGeneration': 2,
      'deviceInteractive': true,
      'callOnly': true,
      'allowed': true,
    };

/// A state's fields, compared whole.
(int, int?, int?, String, int, int, bool, bool, bool) _fields(
        AndroidAccessState state) =>
    (
      state.delaySeconds,
      state.bootCount,
      state.deadlineElapsedMs,
      state.state,
      state.revision,
      state.shieldGeneration,
      state.deviceInteractive,
      state.callOnly,
      state.allowed,
    );

void main() {
  group('fromMap', () {
    test('a state with every field set', () {
      expect(_fields(AndroidAccessState.fromMap(_grace())),
          (60, 5, 61000, 'grace', 3, 2, true, true, true));
    });

    test('a locked state with no optional fields', () {
      final state = AndroidAccessState.fromMap({
        'version': 1,
        'delaySeconds': 0,
        'state': 'locked',
        'revision': 1,
        'shieldGeneration': 1,
      });
      expect(
          _fields(state), (0, null, null, 'locked', 1, 1, false, false, false));
    });

    test('the longest delay', () {
      final state = AndroidAccessState.fromMap(_grace(delay: 1800));
      expect(state.delaySeconds, 1800);
    });

    test('a delay that is not offered', () {
      expect(() => AndroidAccessState.fromMap(_grace(delay: 120)),
          throwsFormatException);
    });

    test('a later version', () {
      expect(() => AndroidAccessState.fromMap(_grace(version: 2)),
          throwsFormatException);
    });

    test('an unknown phase', () {
      expect(() => AndroidAccessState.fromMap({..._grace(), 'state': 'paused'}),
          throwsFormatException);
    });
  });

  group('record', () {
    test('the stored state', () {
      expect(AndroidAccessState.fromMap(_grace()).record(), {
        'version': 1,
        'delaySeconds': 60,
        'bootCount': 5,
        'deadlineElapsedMs': 61000,
        'state': 'grace',
      });
    });

    test('a new delay and phase', () {
      expect(
          AndroidAccessState.fromMap(_grace())
              .record(delay: 300, phase: 'interactive'),
          {
            'version': 1,
            'delaySeconds': 300,
            'bootCount': 5,
            'deadlineElapsedMs': 61000,
            'state': 'interactive',
          });
    });
  });
}
