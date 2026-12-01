// Where a message's context menu opens in an 800 x 600 viewport.
import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/conversation/message_menu_placement.dart';

const _viewport = Size(800, 600);
const _menu = Size(200, 100);

({Offset topLeft, Offset origin}) _place(Offset position,
        {EdgeInsets padding = EdgeInsets.zero, Size viewport = _viewport}) =>
    MessageMenuPlacement(padding).place(position, _menu, viewport);

void main() {
  group('MessageMenuPlacement', () {
    group('insets', () {
      test('no padding keeps 8 from every edge', () {
        expect(const MessageMenuPlacement(EdgeInsets.zero).insets,
            const EdgeInsets.all(8));
      });

      test('a keyboard adds to the bottom', () {
        expect(const MessageMenuPlacement(EdgeInsets.only(bottom: 240)).insets,
            const EdgeInsets.fromLTRB(8, 8, 8, 248));
      });
    });

    group('place', () {
      test('room on every side opens at the cursor', () {
        expect(_place(const Offset(100, 100)),
            (topLeft: const Offset(100, 100), origin: Offset.zero));
      });

      test('a menu that ends exactly on the right edge stays', () {
        expect(_place(const Offset(592, 100)),
            (topLeft: const Offset(592, 100), origin: Offset.zero));
      });

      test('a menu one past the right edge flips left', () {
        expect(_place(const Offset(593, 100)),
            (topLeft: const Offset(393, 100), origin: const Offset(200, 0)));
      });

      test('a menu past the bottom edge flips up', () {
        expect(_place(const Offset(100, 550)),
            (topLeft: const Offset(100, 450), origin: const Offset(0, 100)));
      });

      test('a menu in the bottom-right corner flips both ways', () {
        expect(_place(const Offset(780, 580)),
            (topLeft: const Offset(580, 480), origin: const Offset(200, 100)));
      });

      test('a flipped menu that would cross the left edge stays inside', () {
        expect(_place(const Offset(150, 100), viewport: const Size(300, 600)),
            (topLeft: const Offset(8, 100), origin: const Offset(200, 0)));
      });

      test('a cursor inside the margin moves the menu clear of the edge', () {
        expect(_place(const Offset(2, 3)),
            (topLeft: const Offset(8, 8), origin: Offset.zero));
      });

      test('a keyboard lifts a menu above it', () {
        expect(
            _place(const Offset(100, 300),
                padding: const EdgeInsets.only(bottom: 240)),
            (topLeft: const Offset(100, 200), origin: const Offset(0, 100)));
      });

      test('insets larger than the viewport pin the menu to their corner', () {
        expect(
            _place(const Offset(100, 100),
                padding: const EdgeInsets.only(bottom: 700)),
            (topLeft: const Offset(100, 8), origin: const Offset(0, 100)));
      });
    });
  });
}
