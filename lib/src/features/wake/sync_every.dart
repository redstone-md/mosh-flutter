import 'dart:async';

/// Runs `sync` every `interval`, one run at a time. A failed run goes to
/// `failed` and is left to the next tick. Every wake loop runs on it: the
/// sender, the previews, and the request handle joins and rotations.
Timer syncEvery(Duration interval, Future<void> Function() sync,
    void Function(Object error) failed) {
  var running = false;
  return Timer.periodic(interval, (_) async {
    if (running) return;
    running = true;
    try {
      await sync();
    } on Object catch (error) {
      failed(error);
    } finally {
      running = false;
    }
  });
}
