import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/voice_call/call_preview_geometry.dart';
import 'package:mosh/src/state/call_preview_layout_provider.dart';

/// A room 400 px on its shorter side: shares run from 96 / 400 to 0.6.
const _room = CallPreviewRoom(Size(640, 400));

/// A 16:9 preview in [_room].
const _box = Size(160, 90);

void main() {
  group('CallPreviewRoom', () {
    group('fits', () {
      test('a room whose largest preview is just over the floor', () {
        expect(const CallPreviewRoom(Size(200, 81)).fits, isTrue);
      });

      test('a room whose largest preview is exactly the floor', () {
        expect(const CallPreviewRoom(Size(200, 80)).fits, isTrue);
      });

      test('a room whose largest preview is just under the floor', () {
        expect(const CallPreviewRoom(Size(200, 79)).fits, isFalse);
      });

      test('an empty room', () {
        expect(const CallPreviewRoom(Size.zero).fits, isFalse);
      });
    });

    group('clampShare', () {
      test('a share under the least side', () {
        expect(_room.clampShare(0.1), 0.24);
      });

      test('a share on the least side', () {
        expect(_room.clampShare(0.24), 0.24);
      });

      test('a share between the bounds', () {
        expect(_room.clampShare(0.4), 0.4);
      });

      test('a share on the most', () {
        expect(_room.clampShare(0.6), 0.6);
      });

      test('a share over the most', () {
        expect(_room.clampShare(0.9), 0.6);
      });

      test('a room too small for the least side holds its most', () {
        expect(const CallPreviewRoom(Size(100, 100)).clampShare(0.3), 0.6);
      });
    });

    group('box', () {
      test('a wide picture', () {
        expect(_room.box(0.4, 16 / 9), const Size(160, 90));
      });

      test('a square picture', () {
        expect(_room.box(0.4, 1), const Size(160, 160));
      });

      test('an upright picture', () {
        expect(_room.box(0.4, 9 / 16), const Size(90, 160));
      });

      test('a share over the most', () {
        expect(_room.box(0.9, 1), const Size(240, 240));
      });
    });

    group('corner', () {
      test('top left', () {
        expect(_room.corner(CallPreviewCorner.topLeft, _box), Offset.zero);
      });

      test('top right', () {
        expect(_room.corner(CallPreviewCorner.topRight, _box),
            const Offset(480, 0));
      });

      test('bottom left', () {
        expect(_room.corner(CallPreviewCorner.bottomLeft, _box),
            const Offset(0, 310));
      });

      test('bottom right', () {
        expect(_room.corner(CallPreviewCorner.bottomRight, _box),
            const Offset(480, 310));
      });
    });

    group('clamp', () {
      test('a place inside the room', () {
        expect(
            _room.clamp(const Offset(100, 100), _box), const Offset(100, 100));
      });

      test('a place past the far edges', () {
        expect(
            _room.clamp(const Offset(600, 400), _box), const Offset(480, 310));
      });

      test('a place before the near edges', () {
        expect(_room.clamp(const Offset(-20, -20), _box), Offset.zero);
      });

      test('a box larger than the room', () {
        expect(_room.clamp(const Offset(50, 50), const Size(700, 450)),
            Offset.zero);
      });
    });

    group('nearest', () {
      test('a middle in the top left quarter', () {
        expect(_room.nearest(const Offset(100, 50), _box),
            CallPreviewCorner.topLeft);
      });

      test('a middle in the top right quarter', () {
        expect(_room.nearest(const Offset(400, 50), _box),
            CallPreviewCorner.topRight);
      });

      test('a middle in the bottom left quarter', () {
        expect(_room.nearest(const Offset(100, 250), _box),
            CallPreviewCorner.bottomLeft);
      });

      test('a middle in the bottom right quarter', () {
        expect(_room.nearest(const Offset(400, 250), _box),
            CallPreviewCorner.bottomRight);
      });

      test('a middle exactly on the centre lines', () {
        expect(_room.nearest(const Offset(240, 155), _box),
            CallPreviewCorner.bottomRight);
      });
    });
  });

  group('CallPreviewGrip', () {
    group('at', () {
      CallPreviewGrip? at(Offset point, CallPreviewCorner corner) =>
          CallPreviewGrip.at(point, _box, corner);

      test('the inner corner of a bottom right preview', () {
        final grip = at(const Offset(4, 4), CallPreviewCorner.bottomRight);
        expect((grip?.vertical, grip?.horizontal), (true, true));
      });

      test('the inner vertical edge of a bottom right preview', () {
        final grip = at(const Offset(4, 45), CallPreviewCorner.bottomRight);
        expect((grip?.vertical, grip?.horizontal), (true, false));
      });

      test('the inner horizontal edge of a bottom right preview', () {
        final grip = at(const Offset(80, 4), CallPreviewCorner.bottomRight);
        expect((grip?.vertical, grip?.horizontal), (false, true));
      });

      test('a point exactly on the grip width', () {
        final grip = at(const Offset(8, 45), CallPreviewCorner.bottomRight);
        expect((grip?.vertical, grip?.horizontal), (true, false));
      });

      test('a point just past the grip width', () {
        expect(
            at(const Offset(8.5, 45), CallPreviewCorner.bottomRight), isNull);
      });

      test('the outer edge of a bottom right preview', () {
        expect(
            at(const Offset(156, 45), CallPreviewCorner.bottomRight), isNull);
      });

      test('the inner corner of a top left preview', () {
        final grip = at(const Offset(156, 86), CallPreviewCorner.topLeft);
        expect((grip?.vertical, grip?.horizontal), (true, true));
      });
    });

    group('cursor', () {
      test('both edges of a bottom right preview', () {
        expect(
            const CallPreviewGrip(CallPreviewCorner.bottomRight,
                    vertical: true, horizontal: true)
                .cursor,
            SystemMouseCursors.resizeUpLeftDownRight);
      });

      test('both edges of a top right preview', () {
        expect(
            const CallPreviewGrip(CallPreviewCorner.topRight,
                    vertical: true, horizontal: true)
                .cursor,
            SystemMouseCursors.resizeUpRightDownLeft);
      });

      test('the vertical edge alone', () {
        expect(
            const CallPreviewGrip(CallPreviewCorner.bottomRight,
                    vertical: true, horizontal: false)
                .cursor,
            SystemMouseCursors.resizeLeftRight);
      });

      test('the horizontal edge alone', () {
        expect(
            const CallPreviewGrip(CallPreviewCorner.bottomRight,
                    vertical: false, horizontal: true)
                .cursor,
            SystemMouseCursors.resizeUpDown);
      });
    });

    group('growth', () {
      const both = CallPreviewGrip(CallPreviewCorner.bottomRight,
          vertical: true, horizontal: true);
      const vertical = CallPreviewGrip(CallPreviewCorner.bottomRight,
          vertical: true, horizontal: false);
      const horizontal = CallPreviewGrip(CallPreviewCorner.bottomRight,
          vertical: false, horizontal: true);

      test('the vertical edge moved away from its corner', () {
        expect(vertical.growth(const Offset(-10, 0), _box), 10);
      });

      test('the vertical edge moved toward its corner', () {
        expect(vertical.growth(const Offset(10, 0), _box), -10);
      });

      test('the vertical edge moved along itself', () {
        expect(vertical.growth(const Offset(0, -10), _box), 0);
      });

      test('the horizontal edge of a wide preview, by its longer side', () {
        expect(horizontal.growth(const Offset(0, -9), _box), 16);
      });

      test('the edge of a top left preview moved away from its corner', () {
        const grip = CallPreviewGrip(CallPreviewCorner.topLeft,
            vertical: true, horizontal: false);
        expect(grip.growth(const Offset(10, 0), _box), 10);
      });

      test('both edges, by the one that grows it most', () {
        expect(both.growth(const Offset(-10, 9), _box), -16);
      });
    });
  });

  group('callStagePreviewPlace', () {
    test('the Call video stage card\'s 480 px stage', () {
      expect(callStagePreviewPlace(const Size(480, 270)),
          (inset: 8.0, room: const Size(120, 254)));
    });

    test('a stage a pixel higher than both insets', () {
      expect(callStagePreviewPlace(const Size(600, 21)),
          (inset: 10.0, room: const Size(150, 1)));
    });

    test('a stage exactly as high as both insets', () {
      expect(callStagePreviewPlace(const Size(600, 20)),
          (inset: 10.0, room: const Size(150, 0)));
    });

    test('a stage too flat for both insets', () {
      expect(callStagePreviewPlace(const Size(600, 16)),
          (inset: 10.0, room: const Size(150, 0)));
    });

    test('an empty stage', () {
      expect(callStagePreviewPlace(Size.zero), (inset: 0.0, room: Size.zero));
    });
  });
}
