import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

import 'call_preview_geometry.dart';
import 'call_video_stage.dart';
import 'call_video_surfaces.dart';
import 'call_video_textures.dart';

/// Your own camera over the other side's video in the open call, in the
/// room its top row and its dock leave. It stands in a corner of that room,
/// so beside a picture narrower or flatter than the window it takes the
/// free field, not the picture. A drag moves it and it settles in the
/// nearest corner; a pinch, a mouse on its inner edge and the + and - keys
/// resize it, and the arrow keys send it to another corner. The corner and
/// the size are kept for the next call. A room too small for it shows none.
///
/// It reports a square of its longer side as the local surface from the
/// time the other side's video holds the stage, before your camera's first
/// frame, so the core scales the preview to it in either shape.
class CallSelfPreview extends ConsumerStatefulWidget {
  const CallSelfPreview({super.key, this.picture});
  final CallVideoPicture? picture;

  @override
  ConsumerState<CallSelfPreview> createState() => _CallSelfPreviewState();
}

class _CallSelfPreviewState extends ConsumerState<CallSelfPreview> {
  CallPreviewRoom _room = const CallPreviewRoom(Size.zero);

  /// Where a drag holds it, its top left corner in the room.
  Offset? _drag;

  /// The inner edges a mouse resizes it by, while it does.
  CallPreviewGrip? _grip;

  /// The share as a pinch began.
  double _startShare = 0;

  /// Whether it is on its way to its corner after a drag or a key.
  bool _settling = false;
  bool _focused = false;
  MouseCursor _cursor = MouseCursor.defer;

  CallPreviewLayout get _layout => ref.read(callPreviewLayoutProvider);
  CallPreviewLayoutNotifier get _notifier =>
      ref.read(callPreviewLayoutProvider.notifier);

  @override
  Widget build(BuildContext context) {
    final layout = ref.watch(callPreviewLayoutProvider);
    final settle = _settling && !MediaQuery.disableAnimationsOf(context);
    return Padding(
      padding: const EdgeInsets.all(MoshSpace.s3),
      child: LayoutBuilder(builder: (context, box) {
        final room = _room = CallPreviewRoom(box.biggest);
        // Without room for it, the core still makes the preview it does
        // not show, so it makes it as small as it gets.
        if (!room.fits) {
          return CallVideoSurfaceReport(
              CallVideoSurfaces(
                  local: CallVideoSurfaces.of(context, Size.zero)),
              child: const SizedBox.shrink());
        }
        final square = Size.square(room.box(layout.share, 1).width);
        return CallVideoSurfaceReport(
            CallVideoSurfaces(local: CallVideoSurfaces.of(context, square)),
            child: Stack(children: [
              if (widget.picture case final picture?)
                _placed(context, picture, layout, settle: settle),
            ]));
      }),
    );
  }

  /// The [picture] in its corner of the room, or where a drag holds it.
  Widget _placed(
      BuildContext context, CallVideoPicture picture, CallPreviewLayout layout,
      {required bool settle}) {
    final size = _room.box(layout.share, picture.aspectRatio);
    final drag = _drag;
    final at = drag == null
        ? _room.corner(layout.corner, size)
        : _room.clamp(drag, size);
    return AnimatedPositioned(
        duration: settle ? MoshMotion.spatialDefault.duration : Duration.zero,
        curve: MoshMotion.spatialDefault.curve,
        onEnd: () => _settling = false,
        left: at.dx,
        top: at.dy,
        width: size.width,
        height: size.height,
        child: _handled(context, picture, layout, size, at));
  }

  Widget _handled(BuildContext context, CallVideoPicture picture,
      CallPreviewLayout layout, Size size, Offset at) {
    final l = AppLocalizations.of(context)!;
    final shown = _room.clampShare(layout.share);
    String percent(double share) =>
        '${(_room.clampShare(share) / CallPreviewRoom.mostShare * 100).round()}%';
    return Semantics(
      container: true,
      excludeSemantics: true,
      image: true,
      label: l.callLocalPreview,
      value: percent(shown),
      increasedValue: percent(shown + _keyStep),
      decreasedValue: percent(shown - _keyStep),
      onIncrease: () => _resize(shown + _keyStep),
      onDecrease: () => _resize(shown - _keyStep),
      customSemanticsActions: {
        for (final corner in CallPreviewCorner.values)
          if (corner != layout.corner)
            CustomSemanticsAction(label: _cornerLabel(l, corner)): () =>
                _place(corner),
      },
      child: Focus(
        onFocusChange: (focused) => setState(() => _focused = focused),
        onKeyEvent: (_, event) => _key(event, layout),
        child: MouseRegion(
          cursor: _cursor,
          onHover: (event) => _hover(
              CallPreviewGrip.at(event.localPosition, size, layout.corner)
                  ?.cursor),
          onExit: (_) => _hover(null),
          child: GestureDetector(
            // A drag follows the pointer from the press, slop included.
            dragStartBehavior: DragStartBehavior.down,
            onScaleStart: (details) => _start(details, size, at),
            onScaleUpdate: (details) => _update(details, size),
            onScaleEnd: (_) => _end(size),
            child: CallPreviewFrame(
                picture: picture, label: l.callLocalPreview, focused: _focused),
          ),
        ),
      ),
    );
  }

  void _hover(MouseCursor? cursor) {
    cursor ??= MouseCursor.defer;
    if (cursor != _cursor) setState(() => _cursor = cursor!);
  }

  void _start(ScaleStartDetails details, Size size, Offset at) {
    _startShare = _room.clampShare(_layout.share);
    _grip = details.kind == PointerDeviceKind.mouse
        ? CallPreviewGrip.at(details.localFocalPoint, size, _layout.corner)
        : null;
    // A trackpad's two fingers scroll or pinch; only its pinch counts.
    final moves = _grip == null && details.kind != PointerDeviceKind.trackpad;
    setState(() {
      _settling = false;
      _drag = moves ? at : null;
    });
  }

  void _update(ScaleUpdateDetails details, Size size) {
    final grip = _grip;
    if (grip != null) {
      // From the size shown, so a pointer past a bound turns back at once.
      final grown = grip.growth(details.focalPointDelta, size) / _room.side;
      _notifier.preview(_layout.copyWith(
          share: _room.clampShare(_room.clampShare(_layout.share) + grown)));
      return;
    }
    final drag = _drag;
    if (details.pointerCount > 1 || drag == null) {
      _notifier.preview(_layout.copyWith(
          share: _room.clampShare(_startShare * details.scale)));
    }
    if (drag != null) {
      setState(() => _drag = _room.clamp(drag + details.focalPointDelta, size));
    }
  }

  void _end(Size size) {
    final drag = _drag;
    _grip = null;
    if (drag == null) {
      _notifier.save();
      return;
    }
    setState(() {
      _drag = null;
      _settling = true;
    });
    _notifier.set(_layout.copyWith(corner: _room.nearest(drag, size)));
  }

  void _place(CallPreviewCorner corner) {
    setState(() => _settling = true);
    _notifier.set(_layout.copyWith(corner: corner));
  }

  void _resize(double share) =>
      _notifier.set(_layout.copyWith(share: _room.clampShare(share)));

  KeyEventResult _key(KeyEvent event, CallPreviewLayout layout) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final corner = layout.corner;
    final key = event.logicalKey;
    final to = switch (key) {
      LogicalKeyboardKey.arrowLeft =>
        CallPreviewCorner.of(left: true, top: corner.top),
      LogicalKeyboardKey.arrowRight =>
        CallPreviewCorner.of(left: false, top: corner.top),
      LogicalKeyboardKey.arrowUp =>
        CallPreviewCorner.of(left: corner.left, top: true),
      LogicalKeyboardKey.arrowDown =>
        CallPreviewCorner.of(left: corner.left, top: false),
      _ => null,
    };
    if (to != null) {
      if (to != corner) _place(to);
      return KeyEventResult.handled;
    }
    final step = switch (key) {
      LogicalKeyboardKey.equal || LogicalKeyboardKey.numpadAdd => _keyStep,
      LogicalKeyboardKey.minus ||
      LogicalKeyboardKey.numpadSubtract =>
        -_keyStep,
      _ => null,
    };
    if (step == null) return KeyEventResult.ignored;
    _resize(_room.clampShare(layout.share) + step);
    return KeyEventResult.handled;
  }

  static String _cornerLabel(AppLocalizations l, CallPreviewCorner corner) =>
      switch (corner) {
        CallPreviewCorner.topLeft => l.callPreviewToTopLeft,
        CallPreviewCorner.topRight => l.callPreviewToTopRight,
        CallPreviewCorner.bottomLeft => l.callPreviewToBottomLeft,
        CallPreviewCorner.bottomRight => l.callPreviewToBottomRight,
      };
}

/// How much a key or a screen reader's step resizes it.
const _keyStep = 0.05;
