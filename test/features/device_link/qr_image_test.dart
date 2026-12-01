import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;
import 'package:mosh/src/app/mosh_theme.dart';
import 'package:mosh/src/features/device_link/device_link_qr.dart';
import 'package:mosh/src/features/device_link/qr_image.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../support/pump.dart';
import '../../support/device_link_fixture.dart';

void main() {
  // The light theme swaps the tones the QR is drawn in. Its plate must stay
  // the light one in both: an inverted code does not scan reliably.
  for (final (name, colors) in [
    ('dark', MoshColors.dark),
    ('light', MoshColors.light)
  ]) {
    testWidgets(
        'a real rendered pairing QR can be imported from a desktop image, '
        '$name theme', (tester) async {
      final link = deviceLinkQrFixture();
      const imageKey = ValueKey('rendered device QR');
      await pumpScreen(
          tester,
          Theme(
              data: buildMoshTheme(colors),
              child: Center(
                  child: SizedBox(
                      width: 300,
                      height: 300,
                      child: RepaintBoundary(
                          key: imageKey,
                          child: ColoredBox(
                              color: colors.surface,
                              child: DeviceLinkQr(
                                  uri: link, label: 'Device QR')))))));
      final qr = tester.widget<QrImageView>(find.byType(QrImageView));
      expect(qr.backgroundColor.computeLuminance(),
          greaterThan(qr.dataModuleStyle.color!.computeLuminance() + 0.5));
      expect(qr.eyeStyle.color, qr.dataModuleStyle.color);
      final boundary =
          tester.renderObject<RenderRepaintBoundary>(find.byKey(imageKey));
      await tester.runAsync(() async {
        final image = await boundary.toImage();
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        expect(await decodeDeviceQr(bytes!.buffer.asUint8List()), link);
        image.dispose();
      });
    });
  }

  // Regression (CodeAnt PR #7): pixels went to the reader in the wrong
  // channel order. Blue on light yellow has one brightness in that order,
  // so the colored code read as blank.
  test('a QR drawn in blue on yellow is imported', () async {
    final link = deviceLinkQrFixture();
    final code = QrImage(QrValidator.validate(
            data: link,
            version: QrVersions.auto,
            errorCorrectionLevel: QrErrorCorrectLevel.L)
        .qrCode!);
    const scale = 6, quiet = 4;
    final side = (code.moduleCount + 2 * quiet) * scale;
    final image = img.Image(width: side, height: side)
      ..clear(img.ColorRgb8(255, 255, 128));
    for (var row = 0; row < code.moduleCount; row++) {
      for (var col = 0; col < code.moduleCount; col++) {
        if (!code.isDark(row, col)) continue;
        img.fillRect(image,
            x1: (col + quiet) * scale,
            y1: (row + quiet) * scale,
            x2: (col + quiet + 1) * scale - 1,
            y2: (row + quiet + 1) * scale - 1,
            color: img.ColorRgb8(0, 0, 255));
      }
    }

    expect(await decodeDeviceQr(img.encodePng(image)), link);
  });

  group('QrFrame', () {
    group('complete', () {
      QrFrame frame(int bytes, {int width = 4, int height = 3, int? stride}) =>
          QrFrame(Uint8List(bytes),
              width: width, height: height, rowStride: stride ?? width);

      test('every row of an unpadded plane', () {
        expect(frame(12).complete, isTrue);
      });

      test('padded rows whose last row stops at the width', () {
        expect(frame(2 * 6 + 4, stride: 6).complete, isTrue);
      });

      test('a plane one byte short of its last row', () {
        expect(frame(2 * 6 + 3, stride: 6).complete, isFalse);
      });

      test('rows closer together than the width', () {
        expect(frame(12, stride: 3).complete, isFalse);
      });

      test('a frame with no width', () {
        expect(frame(12, width: 0, stride: 4).complete, isFalse);
      });

      test('a frame with no rows', () {
        expect(frame(12, height: 0).complete, isFalse);
      });
    });
  });

  test('invalid and oversized images fail before QR import', () async {
    await expectLater(
        decodeDeviceQr(Uint8List.fromList([1, 2, 3])), throwsFormatException);
    await expectLater(
        decodeDeviceQr(Uint8List(10 * 1024 * 1024 + 1)), throwsFormatException);
  });
}
