import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

/// The one switch that keeps the display awake, shared by everything that
/// needs it: a video call, a video in the media viewer. Each takes a [hold]
/// and gives it back with [release]; the display may sleep once every hold
/// is back, so one owner letting go never puts out another's. A platform
/// that cannot keep the display awake lets it sleep as usual.
abstract final class ScreenAwake {
  static int _holds = 0;

  static void hold() {
    if (_holds++ == 0) _toggle(true);
  }

  static void release() {
    assert(_holds > 0, 'ScreenAwake.release without a hold');
    if (--_holds == 0) _toggle(false);
  }

  static void _toggle(bool awake) =>
      unawaited(WakelockPlus.toggle(enable: awake).catchError((Object error) =>
          debugPrint(
              'Keeping the display awake failed: ${error.runtimeType}')));
}
