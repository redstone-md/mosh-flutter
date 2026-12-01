import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/src/routing/title_bar_fit.dart';

void main() {
  group('titleBarShowsName', () {
    test('a bar just narrower than the name needs', () {
      expect(titleBarShowsName(479.9, 1), isFalse);
    });

    test('a bar exactly as wide as the name needs', () {
      expect(titleBarShowsName(480, 1), isTrue);
    });

    test('a bar that has room only at normal text size', () {
      expect(titleBarShowsName(800, 2), isFalse);
    });

    test('a bar with room at double text size', () {
      expect(titleBarShowsName(960, 2), isTrue);
    });
  });

  group('titleBarPillCompact', () {
    test('a bar just narrower than the full pill needs', () {
      expect(titleBarPillCompact(639.9, 1, call: false), isTrue);
    });

    test('a bar exactly as wide as the full pill needs', () {
      expect(titleBarPillCompact(640, 1, call: false), isFalse);
    });

    test('a bar wide enough at normal text size, at double size', () {
      expect(titleBarPillCompact(1000, 2, call: false), isTrue);
    });

    test('a call beside the pill in a bar just narrower than both need', () {
      expect(titleBarPillCompact(959.9, 1, call: true), isTrue);
    });

    test('a call beside the pill in a bar exactly as wide as both need', () {
      expect(titleBarPillCompact(960, 1, call: true), isFalse);
    });
  });
}
