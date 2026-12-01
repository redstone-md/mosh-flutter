import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/onboarding/display_name_limit.dart';

/// What the field holds after [typed] replaces an empty name.
TextEditingValue _limit(String typed) => const DisplayNameLimit()
    .formatEditUpdate(TextEditingValue.empty, TextEditingValue(text: typed));

// A family emoji is one character of 7 code points.
const _family = '👨‍👩‍👧‍👦';

void main() {
  group('formatEditUpdate', () {
    test('an empty name', () {
      expect(_limit(''), const TextEditingValue(text: ''));
    });

    test('a name of 64 code points', () {
      expect(_limit('a' * 64), TextEditingValue(text: 'a' * 64));
    });

    test('a name of 65 code points', () {
      expect(
          _limit('a' * 65),
          TextEditingValue(
              text: 'a' * 64,
              selection: const TextSelection.collapsed(offset: 64)));
    });

    test('a character that would cross the limit', () {
      final kept = 'a' * 60;
      expect(
          _limit('$kept$_family'),
          TextEditingValue(
              text: kept,
              selection: const TextSelection.collapsed(offset: 60)));
    });

    test('ten family emoji', () {
      final kept = _family * 9;
      expect(
          _limit(_family * 10),
          TextEditingValue(
              text: kept,
              selection: TextSelection.collapsed(offset: kept.length)));
    });
  });
}
