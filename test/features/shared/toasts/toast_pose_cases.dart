// Where each toast of the stack sits and how it reads, how a swipe moves and
// ends, and how much room the stack takes.
import 'package:flutter/painting.dart' show Alignment;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/toasts/toast_pose.dart';

/// The desktop stack hangs from the top edge; the phone's sits on the bottom.
const _top = ToastLayout(away: 1);
const _bottom = ToastLayout(away: -1);
const _still = ToastLayout(away: 1, reduceMotion: true);

void main() {
  group('ToastPose', () {
    group('lerp', () {
      test('halfway', () {
        expect(
            ToastPose.lerp(const ToastPose(dy: 0, scale: 1, height: 20),
                const ToastPose(dy: 10, scale: 0.5, height: 40), 0.5),
            const ToastPose(dy: 5, scale: 0.75, height: 30));
      });

      test('a spring past the end keeps the opacity whole', () {
        expect(
            ToastPose.lerp(const ToastPose(opacity: 0, content: 0),
                    const ToastPose(), 1.5)
                .opacity,
            1);
      });

      test('a spring before the start keeps the blur at none', () {
        expect(
            ToastPose.lerp(
                    const ToastPose(blur: 0), const ToastPose(blur: 2), -0.5)
                .blur,
            0);
      });

      test('an unmeasured start takes the end height at once', () {
        expect(
            ToastPose.lerp(const ToastPose(), const ToastPose(height: 40), 0.1)
                .height,
            40);
      });

      test('an unmeasured end drops the height at once', () {
        expect(
            ToastPose.lerp(const ToastPose(height: 40), const ToastPose(), 0.1)
                .height,
            isNull);
      });
    });

    group('shifted', () {
      test('moves only the travel', () {
        expect(
            const ToastPose(dy: 10, scale: 0.9, opacity: 0.5, height: 40)
                .shifted(-4),
            const ToastPose(dy: 6, scale: 0.9, opacity: 0.5, height: 40));
      });
    });
  });

  group('ToastLayout', () {
    group('entering', () {
      test('a top stack arrives from above, small and soft', () {
        expect(_top.entering,
            const ToastPose(dy: -16, scale: 0.97, opacity: 0, blur: 2));
      });

      test('a bottom stack arrives from below', () {
        expect(_bottom.entering.dy, 16);
      });

      test('reduced motion only fades in', () {
        expect(_still.entering, const ToastPose(opacity: 0));
      });
    });

    group('collapsed', () {
      test('the newest rests at the edge at its own height', () {
        expect(_top.collapsed(0, 50, 40), const ToastPose(height: 40));
      });

      test('one back peeks out, cut to the newest height', () {
        expect(
            _top.collapsed(1, 50, 40),
            const ToastPose(
                dy: 10,
                scale: 1 - 16 / 360,
                opacity: 0.6,
                blur: 1,
                content: 0,
                height: 50));
      });

      test('two back peeks out further and fades more', () {
        expect(
            _top.collapsed(2, 50, 40),
            const ToastPose(
                dy: 20,
                scale: 1 - 2 * (16 / 360),
                opacity: 1 - 0.4 * 1.6,
                blur: 2,
                content: 0,
                height: 50));
      });

      test('one back on a bottom stack peeks out above', () {
        expect(_bottom.collapsed(1, 50, 40).dy, -10);
      });

      test('one back with reduced motion only dims in place', () {
        expect(_still.collapsed(1, 50, 40),
            const ToastPose(opacity: 0.6, content: 0, height: 50));
      });
    });

    group('spread', () {
      test('a bottom stack fans out upward', () {
        expect(_bottom.spread(30, 40), const ToastPose(dy: -30, height: 40));
      });

      test('reduced motion stays in place', () {
        expect(_still.spread(30, 40), const ToastPose(height: 40));
      });
    });

    group('leaving', () {
      const from = ToastPose(dy: 5, content: 1, height: 40);

      test('the newest returns to the edge', () {
        expect(
            _top.leaving(from, toEdge: true),
            const ToastPose(
                dy: -11,
                scale: 0.97,
                opacity: 0,
                blur: 2,
                content: 1,
                height: 40));
      });

      test('an older one falls back into the stack', () {
        expect(
            _top.leaving(from, toEdge: false),
            const ToastPose(
                dy: 30,
                scale: 1 - 3 * (16 / 360),
                opacity: 0,
                blur: 2,
                content: 1,
                height: 40));
      });

      test('reduced motion only fades out', () {
        expect(_still.leaving(from, toEdge: true),
            const ToastPose(opacity: 0, content: 1, height: 40));
      });
    });

    group('origin', () {
      test('a top stack scales toward the top', () {
        expect(_top.origin, Alignment.topCenter);
      });

      test('a bottom stack scales toward the bottom', () {
        expect(_bottom.origin, Alignment.bottomCenter);
      });
    });

    group('resist', () {
      test('a top toast follows the finger up', () {
        expect(_top.resist(-4, -10), -14);
      });

      test('a top toast pulled down moves a fifth as far', () {
        expect(_top.resist(0, 10), 2);
      });

      test('a bottom toast follows the finger down', () {
        expect(_bottom.resist(4, 10), 14);
      });
    });

    group('dismisses', () {
      test('a top toast dragged just past the distance', () {
        expect(_top.dismisses(-36.5, 0), isTrue);
      });

      test('a top toast dragged exactly the distance', () {
        expect(_top.dismisses(-36, 0), isFalse);
      });

      test('a top toast flung just past the speed', () {
        expect(_top.dismisses(0, -601), isTrue);
      });

      test('a top toast flung exactly at the speed', () {
        expect(_top.dismisses(0, -600), isFalse);
      });

      test('a top toast dragged and flung away from the edge', () {
        expect(_top.dismisses(60, 900), isFalse);
      });

      test('a bottom toast dragged down past the distance', () {
        expect(_bottom.dismisses(40, 0), isTrue);
      });
    });
  });

  group('toastStackExtent', () {
    test('no toasts', () {
      expect(toastStackExtent([], spread: false), 0);
    });

    test('one toast', () {
      expect(toastStackExtent([50], spread: false), 50);
    });

    test('folded, the older edges peek below the newest', () {
      expect(toastStackExtent([50, 40, 30], spread: false), 70);
    });

    test('fanned out, every toast and the gaps between', () {
      expect(toastStackExtent([50, 40], spread: true), 98);
    });
  });
}
