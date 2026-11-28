import 'package:flutter/material.dart';

import 'mosh_dimensions.dart';
import 'mosh_shapes.dart';
import 'mosh_theme.dart' show MoshColors;

/// One choice of a [MoshSegmented]: the [value] it stands for, the [label]
/// it shows and, where the choice has one, the glyph before the label.
class MoshSegment<T> {
  const MoshSegment(this.value, this.label, {this.icon});

  final T value;
  final String label;
  final IconData? icon;
}

/// The Segmented control card: a recessed pill track around 32 px segments,
/// of which exactly one, [selected], is lit. A press on another segment
/// reports its value to [onChanged]; a null [onChanged] draws the control
/// disabled, the lit segment still marked. [semanticLabel] names the choice
/// to a screen reader, which also hears each segment's name and which one is
/// selected. On a phone every segment sits in a 48 px tap target. It never
/// overflows the place it is given: where that place is narrower than the
/// labels need, the whole control is scaled down, its tap targets with it.
class MoshSegmented<T> extends StatelessWidget {
  const MoshSegmented({
    super.key,
    required this.segments,
    required this.selected,
    required this.onChanged,
    required this.semanticLabel,
  });

  final List<MoshSegment<T>> segments;
  final T selected;
  final ValueChanged<T>? onChanged;
  final String semanticLabel;

  @override
  Widget build(BuildContext context) {
    // The control is as wide as its labels ask for. Where its place is
    // narrower than that, at a large text size on a narrow card, it is scaled
    // down whole, so every label stays readable to its last letter.
    return FittedBox(
      fit: BoxFit.scaleDown,
      child: _track(context),
    );
  }

  Widget _track(BuildContext context) {
    final onChanged = this.onChanged;
    return Semantics(
      container: true,
      label: semanticLabel,
      child: Container(
        padding: const EdgeInsets.all(MoshSpace.s1),
        decoration: ShapeDecoration(
            color: MoshColors.of(context).surfaceContainerLowest,
            shape: MoshShapes.pill),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: MoshSpace.s1,
          children: [
            for (final segment in segments)
              _Segment(
                label: segment.label,
                icon: segment.icon,
                active: segment.value == selected,
                // The lit segment stays pressable, so it keeps its look and
                // its place in the focus order; it has nothing to report.
                onTap: onChanged == null
                    ? null
                    : () {
                        if (segment.value != selected) onChanged(segment.value);
                      },
              ),
          ],
        ),
      ),
    );
  }
}

class _Segment extends StatelessWidget {
  const _Segment({
    required this.label,
    required this.active,
    required this.onTap,
    this.icon,
  });

  final String label;
  final bool active;
  final VoidCallback? onTap;
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    final colors = MoshColors.of(context);
    final color = active ? colors.onSurface : colors.onSurfaceVariant;
    final plate = active ? colors.surfaceBright : Colors.transparent;
    final faded = MoshState.tint(color, MoshState.disabledContent);
    // A text button resized to the card: it brings the pill, the label
    // style and the focus ring. Disabled, it keeps its plate, so the lit
    // segment still reads as the chosen one.
    final style = TextButton.styleFrom(
      foregroundColor: color,
      iconColor: color,
      backgroundColor: plate,
      disabledForegroundColor: faded,
      disabledIconColor: faded,
      disabledBackgroundColor: plate,
      minimumSize: const Size(0, MoshSpace.s8),
      padding: const EdgeInsets.symmetric(horizontal: MoshSpace.s3),
      tapTargetSize: MoshControl.touch(Theme.of(context).platform)
          ? MaterialTapTargetSize.padded
          : MaterialTapTargetSize.shrinkWrap,
      iconSize: MoshSpace.s4,
    ).copyWith(overlayColor: MoshState.layer(colors.onSurface));
    // One node per segment: the button, its name and whether it is the
    // selected one of the group.
    return MergeSemantics(
      child: Semantics(
        selected: active,
        inMutuallyExclusiveGroup: true,
        // The card keeps 4 px between the glyph and the label, half of what
        // a button with an icon does.
        child: TextButton(
          onPressed: onTap,
          style: style,
          child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: MoshSpace.s1,
              children: [
                if (icon != null) Icon(icon),
                Text(label),
              ]),
        ),
      ),
    );
  }
}
