import 'dart:math' as math;

import 'package:flutter/painting.dart';

/// Where a message's context menu sits in its viewport.
class MessageMenuPlacement {
  const MessageMenuPlacement(this.padding);

  /// What the viewport keeps clear: system padding and the keyboard.
  final EdgeInsets padding;

  /// The menu keeps this far from every edge.
  EdgeInsets get insets => padding + const EdgeInsets.all(8);

  /// Places a [menu] opened at [position] in a [viewport]: its top-left
  /// corner, and the corner it grows from, which faces the cursor. A menu
  /// that would cross the right or bottom edge flips to the other side of
  /// the cursor, then stays inside [insets].
  ({Offset topLeft, Offset origin}) place(
      Offset position, Size menu, Size viewport) {
    final insets = this.insets;
    final right = viewport.width - insets.right;
    final bottom = viewport.height - insets.bottom;
    final flipX = position.dx + menu.width > right;
    final flipY = position.dy + menu.height > bottom;
    // Insets can exceed a tiny viewport; keep clamp bounds ordered.
    final x = (flipX ? position.dx - menu.width : position.dx)
        .clamp(insets.left, math.max<double>(insets.left, right - menu.width));
    final y = (flipY ? position.dy - menu.height : position.dy)
        .clamp(insets.top, math.max<double>(insets.top, bottom - menu.height));
    return (
      topLeft: Offset(x, y),
      origin: Offset(flipX ? menu.width : 0, flipY ? menu.height : 0),
    );
  }
}
