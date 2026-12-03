import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/wake/sync_every.dart';

const _interval = Duration(seconds: 10);

void main() {
  // A sync slower than the interval must not overlap itself, and a failure
  // must neither stop the ticks nor pass unseen.
  test('a sync runs every interval, one at a time, and a failure is logged',
      () {
    fakeAsync((clock) {
      final runs = <Completer<void>>[];
      final failures = <Object>[];
      final timer = syncEvery(_interval, () {
        final run = Completer<void>();
        runs.add(run);
        return run.future;
      }, failures.add);

      clock.elapse(_interval * 2);
      expect(runs, hasLength(1), reason: 'the first run is still going');
      runs.single.completeError(StateError('the DM runtime has not started'));
      clock.flushMicrotasks();
      clock.elapse(_interval);

      expect(failures, [isStateError]);
      expect(runs, hasLength(2));
      timer.cancel();
    });
  });
}
