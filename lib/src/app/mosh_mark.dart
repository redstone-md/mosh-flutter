import 'package:flutter/material.dart';

import 'package:mosh/src/app/mosh_shapes.dart';
import 'package:mosh/src/app/mosh_theme.dart' show MoshColors;

/// The app's mark inside the interface: the mesh-node M of
/// `docs/assets/mosh-mark.svg` on a tile in the palette's primary container
/// with the controls' corner, saffron in the light and the dark theme. The
/// app icons keep that file's own colours and corner.
class MoshMark extends StatelessWidget {
  const MoshMark({super.key, required this.size});

  /// The side of the tile.
  final double size;

  @override
  Widget build(BuildContext context) {
    final colors = MoshColors.of(context);
    return CustomPaint(
        size: Size.square(size),
        painter: _MoshMarkPainter(
            colors.primaryContainer, colors.onPrimaryContainer));
  }
}

/// Paints the tile, then the mesh in the SVG's own 32-unit grid, scaled to
/// the tile.
class _MoshMarkPainter extends CustomPainter {
  const _MoshMarkPainter(this.tile, this.mesh);

  final Color tile;
  final Color mesh;

  static const double _grid = 32;

  /// The M's nodes in drawing order: the feet, the shoulders, the middle.
  static const _foot = [Offset(8, 23.2), Offset(24, 23.2)];
  static const _shoulder = [Offset(8, 9.4), Offset(24, 9.4)];
  static const _middle = Offset(16, 17.4);

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRRect(
        MoshShapes.control.toRRect(Offset.zero & size), Paint()..color = tile);
    canvas.scale(size.shortestSide / _grid);
    final links = Path()
      ..moveTo(_foot[0].dx, _foot[0].dy)
      ..lineTo(_shoulder[0].dx, _shoulder[0].dy)
      ..lineTo(_middle.dx, _middle.dy)
      ..lineTo(_shoulder[1].dx, _shoulder[1].dy)
      ..lineTo(_foot[1].dx, _foot[1].dy);
    canvas.drawPath(
        links,
        Paint()
          ..color = mesh
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.9
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round);
    final node = Paint()..color = mesh;
    for (final center in [..._foot, _middle]) {
      canvas.drawCircle(center, 2, node);
    }
    for (final center in _shoulder) {
      canvas.drawCircle(center, 2.3, node);
    }
  }

  @override
  bool shouldRepaint(_MoshMarkPainter old) =>
      old.tile != tile || old.mesh != mesh;
}
