// How a recording's loudness becomes the waveform a voice message carries.
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/voice_levels.dart';

void main() {
  group('voiceLevel', () {
    test('silence at the floor', () {
      expect(voiceLevel(-60), 0);
    });

    test('just above the floor', () {
      expect(voiceLevel(-59), 4);
    });

    test('below the floor', () {
      expect(voiceLevel(-75), 0);
    });

    test('halfway', () {
      expect(voiceLevel(-30), 128);
    });

    test('full scale', () {
      expect(voiceLevel(0), 255);
    });

    test('past full scale', () {
      expect(voiceLevel(3), 255);
    });
  });

  group('voicePeaks', () {
    test('no levels', () {
      expect(voicePeaks([]), List.filled(64, 0));
    });

    test('one level fills every bucket', () {
      expect(voicePeaks([200]), List.filled(64, 200));
    });

    // Regression: the peaks were bucketed against the five-minute maximum,
    // so a short message drew its whole waveform as one bar.
    test('two levels split the buckets in halves', () {
      expect(voicePeaks([10, 20]),
          [...List.filled(32, 10), ...List.filled(32, 20)]);
    });

    test('one level per bucket', () {
      final levels = List.generate(64, (i) => i);
      expect(voicePeaks(levels), levels);
    });

    test('two levels per bucket keep the louder', () {
      expect(voicePeaks(List.generate(128, (i) => i)),
          List.generate(64, (i) => 2 * i + 1));
    });
  });
}
