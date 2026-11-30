import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:mosh/src/app/mosh_dimensions.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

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
class CallPreviewGrip {
  const CallPreviewGrip(this.corner,
      {required this.vertical, required this.horizontal});
  final CallPreviewCorner corner;

  /// Whether it holds the inner vertical edge and the inner horizontal one.
  final bool vertical, horizontal;

  static const _width = MoshSpace.s2;

  static CallPreviewGrip? at(
      Offset point, Size size, CallPreviewCorner corner) {
    final vertical =
        corner.left ? point.dx >= size.width - _width : point.dx <= _width;
    final horizontal =
        corner.top ? point.dy >= size.height - _width : point.dy <= _width;
    return vertical || horizontal
        ? CallPreviewGrip(corner, vertical: vertical, horizontal: horizontal)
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

/// Where your own camera stands over the other side's video on a video
/// stage: how far from the edges of the [stage], and the room it has there,
/// a share of the stage's width and the height its inset leaves. Both grow
/// with the stage. A stage too flat for the inset leaves no height, never
/// less.
({double inset, Size room}) callStagePreviewPlace(Size stage) {
  final inset = stage.width * _stagePreviewInsetShare;
  return (
    inset: inset,
    room: Size(stage.width * _stagePreviewShare,
        math.max(0, stage.height - inset * 2)),
  );
}

/// Your own camera's share of the stage's width.
const _stagePreviewShare = 1 / 4;

/// Its distance from the stage's edges, as a share of that width: 8 px on
/// the Call video stage card's 480 px.
const _stagePreviewInsetShare = 1 / 60;
