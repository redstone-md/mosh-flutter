import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import 'call_video_textures.dart';

/// Keeps the display awake, and on the desktop the system too, while the
/// call's video is on screen: your own camera or the other side's, as
/// FaceTime and Telegram do. A call with video is open or a tile, and both
/// draw its pictures, so a live picture is video on screen. The usual
/// auto-lock returns when the call ends, both cameras go off or the app
/// leaves the screen; a call without video never touches the display.
class CallScreenAwake extends StatefulWidget {
  const CallScreenAwake(
      {super.key,
      required this.inCall,
      required this.video,
      required this.child});
  final bool inCall;
  final ValueListenable<CallVideoPictures> video;
  final Widget child;

  @override
  State<CallScreenAwake> createState() => _CallScreenAwakeState();
}

class _CallScreenAwakeState extends State<CallScreenAwake> {
  late final AppLifecycleListener _lifecycle;
  bool _awake = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onStateChange: (_) => _update());
    widget.video.addListener(_update);
    _update();
  }

  @override
  void didUpdateWidget(CallScreenAwake old) {
    super.didUpdateWidget(old);
    if (old.video != widget.video) {
      old.video.removeListener(_update);
      widget.video.addListener(_update);
    }
    _update();
  }

  @override
  void dispose() {
    widget.video.removeListener(_update);
    _lifecycle.dispose();
    _hold(false);
    super.dispose();
  }

  void _update() {
    final pictures = widget.video.value;
    _hold(widget.inCall &&
        (pictures.local != null || pictures.remote != null) &&
        _onScreen);
  }

  /// A window out of focus, Android's picture-in-picture and iOS's Control
  /// Center are inactive and still show the call.
  static bool get _onScreen => switch (WidgetsBinding.instance.lifecycleState) {
        AppLifecycleState.hidden ||
        AppLifecycleState.paused ||
        AppLifecycleState.detached =>
          false,
        _ => true,
      };

  /// Only the changes reach the platform. A display the platform cannot
  /// keep awake sleeps as usual and the call goes on.
  void _hold(bool awake) {
    if (awake == _awake) return;
    _awake = awake;
    unawaited(WakelockPlus.toggle(enable: awake).catchError((Object error) =>
        debugPrint('Keeping the display awake failed: ${error.runtimeType}')));
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
