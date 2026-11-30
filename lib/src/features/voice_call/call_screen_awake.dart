import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:mosh/src/features/shared/screen_awake.dart';

import 'call_video_textures.dart';

/// Keeps the display awake, and on the desktop the system too, while the
/// call's video is on screen: your own camera or the other side's, as
/// FaceTime and Telegram do. A call that has had video shows open or as a
/// tile, never as a plate or strip, so a live picture is on screen. The usual
/// auto-lock returns when the call ends or both cameras go off; a call
/// without video never touches the display. [ScreenAwake] shares the hold
/// with the media viewer and lets go while the app is off screen.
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
  bool _awake = false;

  @override
  void initState() {
    super.initState();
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
    _hold(false);
    super.dispose();
  }

  void _update() {
    final pictures = widget.video.value;
    _hold(widget.inCall && (pictures.local != null || pictures.remote != null));
  }

  /// The call takes one hold, from the first picture to the last.
  void _hold(bool awake) {
    if (awake == _awake) return;
    _awake = awake;
    awake ? ScreenAwake.hold() : ScreenAwake.release();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
