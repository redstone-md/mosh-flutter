import 'dart:math' as math;

import 'package:flutter/foundation.dart' show immutable;

import 'package:mosh/src/features/sessions/rail_compact.dart'
    show kRailCompactWidth;
import 'package:mosh/src/features/sessions/rail_item.dart' show kRailWidth;
import 'package:mosh/src/state/rail_layout_provider.dart' show RailLayout;

/// Narrowest expanded chat list.
const double kRailMinWidth = 268;

/// Widest expanded chat list.
const double kRailMaxWidth = 480;

/// Room the conversation keeps beside a widened list.
const double kChatMinWidth = 320;

/// A drag that leaves the list narrower than this collapses it.
const double _kCollapseBelow = (kRailMinWidth + kRailCompactWidth) / 2;

/// The expanded list's width for a [chosen] width in a [total] wide row:
/// the window-relative default when nothing was chosen, and never so wide
/// that the conversation drops below [kChatMinWidth].
double railWidthFor(double? chosen, double total) {
  final widest =
      math.max(kRailMinWidth, math.min(kRailMaxWidth, total - kChatMinWidth));
  final width =
      chosen ?? (total * 0.28).roundToDouble().clamp(kRailMinWidth, kRailWidth);
  return width.clamp(kRailMinWidth, widest);
}

/// The layout a drag of the list's edge asks for once the list would be
/// [raw] wide in a [total] wide row: the strip below the collapse point,
/// keeping the width [current] had, else an expanded list within its bounds.
RailLayout railLayoutForDrag(RailLayout current, double raw, double total) =>
    raw < _kCollapseBelow
        ? current.copyWith(collapsed: true)
        : RailLayout(width: railWidthFor(raw, total), collapsed: false);

/// What one keyboard step on the list's edge does.
sealed class RailStep {
  const RailStep();
}

/// Collapse the list to its strip, or expand it from there.
final class RailStepToggle extends RailStep {
  const RailStepToggle();
}

/// Resize the expanded list to [width].
@immutable
final class RailStepResize extends RailStep {
  const RailStepResize(this.width);

  final double width;

  @override
  bool operator ==(Object other) =>
      other is RailStepResize && other.width == width;

  @override
  int get hashCode => width.hashCode;
}

/// The step of [step] pixels on a list [width] wide in a [total] wide row:
/// the strip only expands, toward its own side it does nothing (null); the
/// narrowest expanded list collapses on a step narrower.
RailStep? railStepFor(
    RailLayout layout, double width, double step, double total) {
  if (layout.collapsed) return step > 0 ? const RailStepToggle() : null;
  if (step < 0 && width <= kRailMinWidth) return const RailStepToggle();
  return RailStepResize(railWidthFor(width + step, total));
}
