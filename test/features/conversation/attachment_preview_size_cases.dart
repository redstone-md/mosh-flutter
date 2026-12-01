import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;
import 'package:mosh/src/features/conversation/attachment_card.dart';
import 'package:mosh/src/features/conversation/attachment_preview_image.dart';

void main() {
  test('JPEG and PNG headers reveal dimensions without decoding', () {
    final jpeg = img.encodeJpg(img.Image(width: 48, height: 32));
    final png = img.encodePng(img.Image(width: 24, height: 40));
    expect(encodedImageSize(jpeg), const Size(48, 32));
    expect(encodedImageSize(png), const Size(24, 40));
    // Fill bytes may precede any marker.
    final padded = Uint8List.fromList([...jpeg.take(2), 0xFF, ...jpeg.skip(2)]);
    expect(encodedImageSize(padded), const Size(48, 32));
  });

  test('EXIF orientations 5-8 swap the stored JPEG axes', () {
    for (final (orientation, size) in [
      (1, const Size(48, 32)),
      (6, const Size(32, 48)),
      (8, const Size(32, 48)),
    ]) {
      final image = img.Image(width: 48, height: 32)
        ..exif.imageIfd.orientation = orientation;
      expect(encodedImageSize(img.encodeJpg(image)), size);
    }
  });

  test('truncated, unknown or empty images reveal no size', () {
    final jpeg = img.encodeJpg(img.Image(width: 48, height: 32));
    expect(encodedImageSize(Uint8List(0)), isNull);
    expect(encodedImageSize(Uint8List.fromList([1, 2, 3, 4])), isNull);
    expect(encodedImageSize(Uint8List.sublistView(jpeg, 0, 30)), isNull);
    expect(encodedImageSize(img.encodeGif(img.Image(width: 4, height: 4))),
        isNull);
    final empty = img.encodePng(img.Image(width: 1, height: 1))
      ..setRange(16, 24, List.filled(8, 0));
    expect(encodedImageSize(empty), isNull);
  });

  group('attachmentPreviewHeight', () {
    test('a landscape picture', () {
      expect(attachmentPreviewHeight(const Size(300, 200), width: 320),
          closeTo(213.3, 0.1));
    });

    test('a landscape picture in a narrower bubble', () {
      expect(attachmentPreviewHeight(const Size(300, 200), width: 240), 160);
    });

    test('a tall portrait', () {
      expect(attachmentPreviewHeight(const Size(10, 100), width: 320),
          kAttachmentPreviewMaxHeight);
    });

    test('a thin panorama', () {
      expect(attachmentPreviewHeight(const Size(100, 1), width: 320),
          kAttachmentPreviewMinHeight);
    });

    // With no size to go by, the Media card's own preview.
    test('no size on the desktop', () {
      expect(attachmentPreviewHeight(null, width: 320), 200);
    });

    test('no size on the phone', () {
      expect(attachmentPreviewHeight(null, width: 244), 148);
    });
  });
}
