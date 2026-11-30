import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/routing/rail_width.dart';
import 'package:mosh/src/state/rail_layout_provider.dart' show RailLayout;

void main() {
  group('railWidthFor', () {
    test('no width chosen in a 1200px row', () {
      expect(railWidthFor(null, 1200), 336);
    });

    test('no width chosen in a wide row', () {
      expect(railWidthFor(null, 2000), 340);
    });

    test('no width chosen in a narrow row', () {
      expect(railWidthFor(null, 800), 268);
    });

    test('a width past the widest list', () {
      expect(railWidthFor(900, 1200), 480);
    });

    test('a width that would crowd the conversation', () {
      expect(railWidthFor(450, 700), 380);
    });

    test('a width below the narrowest list', () {
      expect(railWidthFor(100, 1200), 268);
    });

    test('a row too narrow for both', () {
      expect(railWidthFor(400, 581), 268);
    });
  });

  group('railLayoutForDrag', () {
    test('a drag to a width in bounds', () {
      expect(railLayoutForDrag(const RailLayout(width: 336), 416, 1200),
          const RailLayout(width: 416));
    });

    test('a drag past the widest list', () {
      expect(railLayoutForDrag(const RailLayout(width: 336), 600, 1200),
          const RailLayout(width: 480));
    });

    test('a drag onto the collapse point', () {
      expect(railLayoutForDrag(const RailLayout(width: 300), 174, 1200),
          const RailLayout(width: 268));
    });

    test('a drag just below the collapse point', () {
      expect(railLayoutForDrag(const RailLayout(width: 300), 173.9, 1200),
          const RailLayout(width: 300, collapsed: true));
    });

    test('a drag below the collapse point with no width chosen', () {
      expect(railLayoutForDrag(const RailLayout(), 100, 1200),
          const RailLayout(collapsed: true));
    });

    test('a drag out of the strip', () {
      expect(
          railLayoutForDrag(
              const RailLayout(width: 400, collapsed: true), 192, 1200),
          const RailLayout(width: 268));
    });

    test('a drag within the strip', () {
      expect(
          railLayoutForDrag(
              const RailLayout(width: 400, collapsed: true), 100, 1200),
          const RailLayout(width: 400, collapsed: true));
    });
  });

  group('railStepFor', () {
    const strip = RailLayout(width: 300, collapsed: true);
    const list = RailLayout(width: 300);

    test('a step wider from the strip', () {
      expect(railStepFor(strip, 80, 16, 1200), const RailStepToggle());
    });

    test('a step narrower on the strip', () {
      expect(railStepFor(strip, 80, -16, 1200), isNull);
    });

    test('a step narrower at the narrowest list', () {
      expect(railStepFor(list, 268, -16, 1200), const RailStepToggle());
    });

    test('a step narrower just above the narrowest list', () {
      expect(railStepFor(list, 269, -16, 1200), const RailStepResize(268));
    });

    test('a step narrower', () {
      expect(railStepFor(list, 300, -16, 1200), const RailStepResize(284));
    });

    test('a step wider', () {
      expect(railStepFor(list, 300, 16, 1200), const RailStepResize(316));
    });

    test('a step wider at the widest list', () {
      expect(railStepFor(list, 480, 16, 1200), const RailStepResize(480));
    });
  });
}
