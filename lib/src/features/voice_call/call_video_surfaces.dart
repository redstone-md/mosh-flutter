import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:mosh/src/rust/native_call/types.dart' as native;

/// The device pixels each video lane fills. Rust sends frames at most at
/// these sizes, so every lane arrives no larger than it is shown.
@immutable
class CallVideoSurfaces {
  const CallVideoSurfaces({this.local = unshown, this.remote = unshown});
  final native.Surface local, remote;

  /// A lane a stage does not show. The engine reads it as a surface not yet
  /// reported, the lane another stage covers.
  static const unshown = native.Surface(width: 0, height: 0);

  /// The device pixels of a box of [size] on the screen of [context].
  static native.Surface of(BuildContext context, Size size) =>
      pixels(size, MediaQuery.devicePixelRatioOf(context));

  /// The device pixels of a box of [size] at a device pixel [ratio]. The
  /// engine reads a side of zero as a surface not yet reported and then
  /// converts whole frames, so a shown box is a pixel at least.
  static native.Surface pixels(Size size, double ratio) => native.Surface(
      width: math.max(1, (size.width * ratio).ceil()),
      height: math.max(1, (size.height * ratio).ceil()));

  /// Per lane, the larger of both: enough pixels for either stage.
  CallVideoSurfaces cover(CallVideoSurfaces other) => CallVideoSurfaces(
      local: _larger(local, other.local),
      remote: _larger(remote, other.remote));

  static native.Surface _larger(native.Surface a, native.Surface b) =>
      native.Surface(
          width: a.width > b.width ? a.width : b.width,
          height: a.height > b.height ? a.height : b.height);

  @override
  bool operator ==(Object other) =>
      other is CallVideoSurfaces &&
      other.local == local &&
      other.remote == remote;

  @override
  int get hashCode => Object.hash(local, remote);
}

/// Collects the surfaces of every video stage mounted below it, offstage
/// ones included, and reports what covers them all once a frame changes it.
class CallVideoSurfaceScope extends StatefulWidget {
  const CallVideoSurfaceScope(
      {super.key, required this.onSurfaces, required this.child});
  final void Function(CallVideoSurfaces) onSurfaces;
  final Widget child;

  @override
  State<CallVideoSurfaceScope> createState() => _CallVideoSurfaceScopeState();
}

class _CallVideoSurfaceScopeState extends State<CallVideoSurfaceScope> {
  final _stages = <State, CallVideoSurfaces>{};
  CallVideoSurfaces? _reported;
  bool _scheduled = false;

  void _set(State stage, CallVideoSurfaces? surfaces) {
    if (surfaces == null) {
      _stages.remove(stage);
    } else {
      _stages[stage] = surfaces;
    }
    if (_scheduled) return;
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (!mounted || _stages.isEmpty) return;
      final covering = _stages.values.reduce((a, b) => a.cover(b));
      if (covering == _reported) return;
      _reported = covering;
      widget.onSurfaces(covering);
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// One stage's surfaces, registered with the nearest [CallVideoSurfaceScope]
/// while it is mounted.
class CallVideoSurfaceReport extends StatefulWidget {
  const CallVideoSurfaceReport(this.surfaces, {super.key, required this.child});
  final CallVideoSurfaces surfaces;
  final Widget child;

  @override
  State<CallVideoSurfaceReport> createState() => _CallVideoSurfaceReportState();
}

class _CallVideoSurfaceReportState extends State<CallVideoSurfaceReport> {
  _CallVideoSurfaceScopeState? _scope;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final scope =
        context.findAncestorStateOfType<_CallVideoSurfaceScopeState>();
    if (identical(scope, _scope)) return;
    _scope?._set(this, null);
    _scope = scope?.._set(this, widget.surfaces);
  }

  @override
  void didUpdateWidget(CallVideoSurfaceReport old) {
    super.didUpdateWidget(old);
    if (old.surfaces != widget.surfaces) _scope?._set(this, widget.surfaces);
  }

  @override
  void dispose() {
    _scope?._set(this, null);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
