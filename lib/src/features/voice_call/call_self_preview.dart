import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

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
  _Grip? _grip;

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
              _Grip.at(event.localPosition, size, layout.corner)?.cursor),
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
        ? _Grip.at(details.localFocalPoint, size, _layout.corner)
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

/// The room your own camera has in the open call, inside its margin, and
/// its box there. Its longer side is a share of the room's shorter [side],
/// at least [_leastSide] px where the room has them and at most [mostShare].
@immutable
class CallPreviewRoom {
  const CallPreviewRoom(this.size);
  final Size size;

  static const _leastSide = 96.0;
  static const mostShare = 0.6;

  /// Below this longer side a preview is too small to be worth showing.
  static const _floor = 48.0;

  double get side => size.shortestSide;
  double get _most => side * mostShare;
  double get _least => math.min(_leastSide, _most);

  bool get fits => _most >= _floor;

  /// [share] within the bounds; the room must [fit] a preview.
  double clampShare(double share) =>
      share.clamp(_least / side, mostShare).toDouble();

  /// The box of a picture of [ratio] at [share].
  Size box(double share, double ratio) {
    final longer = clampShare(share) * side;
    return ratio >= 1
        ? Size(longer, longer / ratio)
        : Size(longer * ratio, longer);
  }

  /// The top left of a [box] in [corner].
  Offset corner(CallPreviewCorner corner, Size box) => Offset(
      corner.left ? 0 : size.width - box.width,
      corner.top ? 0 : size.height - box.height);

  /// [at] kept inside the room for a [box].
  Offset clamp(Offset at, Size box) => Offset(
      at.dx.clamp(0, math.max(0, size.width - box.width)).toDouble(),
      at.dy.clamp(0, math.max(0, size.height - box.height)).toDouble());

  /// The corner nearest to a [box] at [at]: the one of the room's quarter
  /// its middle is in.
  CallPreviewCorner nearest(Offset at, Size box) {
    final middle = box.center(at);
    return CallPreviewCorner.of(
        left: middle.dx < size.width / 2, top: middle.dy < size.height / 2);
  }
}

/// The inner edges of a preview a mouse resizes it by: those that face the
/// room, as its corner holds the other two.
@immutable
class _Grip {
  const _Grip(this.corner, {required this.vertical, required this.horizontal});
  final CallPreviewCorner corner;

  /// Whether it holds the inner vertical edge and the inner horizontal one.
  final bool vertical, horizontal;

  static const _width = MoshSpace.s2;

  static _Grip? at(Offset point, Size size, CallPreviewCorner corner) {
    final vertical =
        corner.left ? point.dx >= size.width - _width : point.dx <= _width;
    final horizontal =
        corner.top ? point.dy >= size.height - _width : point.dy <= _width;
    return vertical || horizontal
        ? _Grip(corner, vertical: vertical, horizontal: horizontal)
        : null;
  }

  MouseCursor get cursor => vertical && horizontal
      ? corner.left == corner.top
          ? SystemMouseCursors.resizeUpLeftDownRight
          : SystemMouseCursors.resizeUpRightDownLeft
      : vertical
          ? SystemMouseCursors.resizeLeftRight
          : SystemMouseCursors.resizeUpDown;

  /// How far a pointer move of [delta] grows the longer side of a [size]
  /// box: away from its corner grows it.
  double growth(Offset delta, Size size) {
    final x = vertical ? delta.dx * (corner.left ? 1 : -1) : 0.0;
    final y = horizontal ? delta.dy * (corner.top ? 1 : -1) : 0.0;
    final scale = size.longestSide;
    final grown = [x * scale / size.width, y * scale / size.height];
    return grown.reduce((a, b) => a.abs() >= b.abs() ? a : b);
  }
}
