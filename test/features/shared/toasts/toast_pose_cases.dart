// Where each toast of the stack sits and how it reads, how a swipe moves and
// ends, and how much room the stack takes.
import 'package:flutter/painting.dart' show Alignment;
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/toasts/toast_motion.dart';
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
      test('a top stack arrives from above, small, unseen and soft', () {
        final pose = _top.entering;
        expect((pose.dy < 0, pose.scale < 1, pose.opacity, pose.blur > 0),
            (true, true, 0, true));
      });

      test('a bottom stack arrives from below', () {
        expect(_bottom.entering.dy, -_top.entering.dy);
      });

      test('reduced motion only fades in', () {
        expect(_still.entering, const ToastPose(opacity: 0));
      });
    });

    group('collapsed', () {
      test('the newest rests at the edge at its own height', () {
        expect(_top.collapsed(0, 50, 40), const ToastPose(height: 40));
      });

      test('one back peeks out below, smaller and dimmed, its text hidden', () {
        final pose = _top.collapsed(1, 50, 40);
        expect((pose.dy > 0, pose.scale < 1, pose.opacity < 1, pose.content),
            (true, true, true, 0));
      });

      test('one back is cut to the newest height', () {
        expect(_top.collapsed(1, 50, 40).height, 50);
      });

      test('two back peeks out further, smaller, dimmer and softer', () {
        final one = _top.collapsed(1, 50, 40);
        final two = _top.collapsed(2, 50, 40);
        expect((
          two.dy > one.dy,
          two.scale < one.scale,
          two.opacity < one.opacity,
          two.blur > one.blur
        ), (
          true,
          true,
          true,
          true
        ));
      });

      test('one back on a bottom stack peeks out above', () {
        expect(_bottom.collapsed(1, 50, 40).dy, -_top.collapsed(1, 50, 40).dy);
      });

      test('one back with reduced motion dims as much, in place', () {
        expect(
            _still.collapsed(1, 50, 40),
            ToastPose(
                opacity: _top.collapsed(1, 50, 40).opacity,
                content: 0,
                height: 50));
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

      test('the newest goes back the way it came, text and height kept', () {
        final arrival = _top.entering;
        expect(
            _top.leaving(from, toEdge: true),
            ToastPose(
                dy: from.dy + arrival.dy,
                scale: arrival.scale,
                opacity: 0,
                blur: arrival.blur,
                content: 1,
                height: 40));
      });

      test('an older one falls back behind the last that peeks out', () {
        final last = _top.collapsed(2, 50, 40);
        final pose = _top.leaving(from, toEdge: false);
        expect((pose.dy > last.dy, pose.scale < last.scale, pose.opacity),
            (true, true, 0));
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
      const distance = ToastMotion.swipeDistance;
      const speed = ToastMotion.swipeVelocity;

      test('a top toast dragged up just past the distance', () {
        expect(_top.dismisses(-(distance + 0.5), 0), isTrue);
      });

      test('a top toast dragged up exactly the distance', () {
        expect(_top.dismisses(-distance, 0), isFalse);
      });

      test('a top toast flung up just past the speed', () {
        expect(_top.dismisses(0, -(speed + 1)), isTrue);
      });

      test('a top toast flung up exactly at the speed', () {
        expect(_top.dismisses(0, -speed), isFalse);
      });

      test('a top toast dragged and flung down, away from the edge', () {
        expect(_top.dismisses(2 * distance, 2 * speed), isFalse);
      });

      test('a bottom toast dragged down past the distance', () {
        expect(_bottom.dismisses(distance + 0.5, 0), isTrue);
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
      expect(toastStackExtent([50, 40, 30], spread: false),
          50 + 2 * ToastMotion.peek);
    });

    test('fanned out, every toast and the gaps between', () {
      expect(toastStackExtent([50, 40], spread: true),
          50 + ToastMotion.spreadGap + 40);
    });
  });
}
