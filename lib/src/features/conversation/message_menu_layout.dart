part of 'message_context_menu.dart';

/// Place and grow from the cursor-facing corner, including a flipped menu.
class _MessageMenuLayout extends FlowDelegate {
  _MessageMenuLayout(this.position, this.padding, this.opacity, this.scale)
      : super(repaint: opacity);
  final Offset position;
  final EdgeInsets padding;
  final Animation<double> opacity;
  final Animation<double> scale;

  MessageMenuPlacement get _placement => MessageMenuPlacement(padding);

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) =>
      constraints.deflate(_placement.insets).loosen();

  @override
  void paintChildren(FlowPaintingContext context) {
    final (:topLeft, :origin) =
        _placement.place(position, context.getChildSize(0)!, context.size);
    context.paintChild(0,
        opacity: opacity.value,
        transform: Matrix4.identity()
          ..translateByDouble(
              topLeft.dx + origin.dx, topLeft.dy + origin.dy, 0, 1)
          ..scaleByDouble(scale.value, scale.value, 1, 1)
          ..translateByDouble(-origin.dx, -origin.dy, 0, 1));
  }

  @override
  bool shouldRepaint(_MessageMenuLayout oldDelegate) =>
      position != oldDelegate.position ||
      padding != oldDelegate.padding ||
      opacity != oldDelegate.opacity ||
      scale != oldDelegate.scale;
}
