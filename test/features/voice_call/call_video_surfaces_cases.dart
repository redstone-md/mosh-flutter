// The device pixels each video lane fills, which Rust sends frames at.
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_video_surfaces.dart';
import 'package:mosh/src/rust/native_call/types.dart' as native;

native.Surface _px(int width, int height) =>
    native.Surface(width: width, height: height);

void main() {
  group('CallVideoSurfaces', () {
    group('pixels', () {
      test('a box at a ratio of 1', () {
        expect(
            CallVideoSurfaces.pixels(const Size(320, 180), 1), _px(320, 180));
      });

      test('a box at a ratio of 2', () {
        expect(
            CallVideoSurfaces.pixels(const Size(320, 180), 2), _px(640, 360));
      });

      test('a box a fraction of a pixel over whole ones', () {
        expect(
            CallVideoSurfaces.pixels(const Size(10.25, 10.25), 2), _px(21, 21));
      });

      test('a box of no height', () {
        expect(CallVideoSurfaces.pixels(const Size(160, 0), 1), _px(160, 1));
      });

      test('a box under a pixel', () {
        expect(CallVideoSurfaces.pixels(const Size(0.4, 0.4), 1), _px(1, 1));
      });

      test('an empty box', () {
        expect(CallVideoSurfaces.pixels(Size.zero, 1), _px(1, 1));
      });
    });

    group('cover', () {
      test('two stages, each larger on one side of a lane', () {
        final a = CallVideoSurfaces(local: _px(320, 90), remote: _px(640, 360));
        final b =
            CallVideoSurfaces(local: _px(160, 180), remote: _px(1280, 720));
        expect(a.cover(b),
            CallVideoSurfaces(local: _px(320, 180), remote: _px(1280, 720)));
      });

      test('a stage that leaves a lane unshown', () {
        final a = CallVideoSurfaces(remote: _px(640, 360));
        final b = CallVideoSurfaces(local: _px(160, 90), remote: _px(320, 180));
        expect(a.cover(b),
            CallVideoSurfaces(local: _px(160, 90), remote: _px(640, 360)));
      });
    });
  });
}
