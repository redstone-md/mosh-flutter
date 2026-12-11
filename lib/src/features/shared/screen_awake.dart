import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:wakelock_plus/wakelock_plus.dart';
import 'package:mosh/src/features/diagnostics/app_log.dart';

/// The one switch that keeps the display awake, shared by everything that
/// needs it: a video call, a video in the media viewer. Each takes a [hold]
/// and gives it back with [release]. The display stays awake while a hold
/// is taken and the app is on screen, so one owner letting go never puts
/// out another's, and an app that left the screen never keeps a desktop
/// from sleeping. A platform that cannot keep the display awake lets it
/// sleep as usual.
abstract final class ScreenAwake {
  static int _holds = 0;
  static bool _awake = false;

  /// Lives as long as the app, from the first hold on.
  static AppLifecycleListener? _lifecycle;

  static void hold() {
    _lifecycle ??= AppLifecycleListener(onStateChange: (_) => _apply());
    _holds++;
    _apply();
  }

  static void release() {
    assert(_holds > 0, 'ScreenAwake.release without a hold');
    _holds--;
    _apply();
  }

  /// A window out of focus, Android's picture-in-picture and iOS's Control
  /// Center are inactive and still show the app.
  static bool get _onScreen => switch (WidgetsBinding.instance.lifecycleState) {
        AppLifecycleState.hidden ||
        AppLifecycleState.paused ||
        AppLifecycleState.detached =>
          false,
        _ => true,
      };

  /// Only the changes reach the platform.
  static void _apply() {
    final awake = _holds > 0 && _onScreen;
    if (awake == _awake) return;
    _awake = awake;
    unawaited(WakelockPlus.toggle(enable: awake).catchError((Object error) =>
        appLog(AppLogLevel.warn,
            'keeping the display awake failed: ${error.runtimeType}')));
  }
}
