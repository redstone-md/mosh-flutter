import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/voice_composer_types.dart';

void main() {
  group('formatVoiceClock', () {
    test('nothing yet', () {
      expect(formatVoiceClock(0), '0:00');
    });

    test('a few seconds', () {
      expect(formatVoiceClock(5000), '0:05');
    });

    test('just short of the next second', () {
      expect(formatVoiceClock(59999), '0:59');
    });

    test('exactly a minute', () {
      expect(formatVoiceClock(60000), '1:00');
    });

    test('past an hour', () {
      expect(formatVoiceClock(6125000), '102:05');
    });

    test('a negative length', () {
      expect(formatVoiceClock(-1500), '0:00');
    });
  });
}
