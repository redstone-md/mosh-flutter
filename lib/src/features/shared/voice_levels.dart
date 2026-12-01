import 'dart:math' as math;
import 'dart:typed_data' show Uint8List;

import 'package:mosh/src/features/shared/voice_composer_types.dart'
    show waveformBuckets;

/// One loudness reading of a recording, 0..255, from the recorder's
/// amplitude in dBFS (-60..0); quieter and louder readings clamp.
int voiceLevel(double dbfs) {
  final normalized = ((dbfs + 60) / 60).clamp(0.0, 1.0);
  return (normalized * 255).round();
}

/// The loudness [levels] as the [waveformBuckets] peaks a voice message
/// carries, spread over the recording's length: each bucket is the loudest
/// level of its share, and with fewer levels than buckets a level fills
/// several.
Uint8List voicePeaks(List<int> levels) {
  final peaks = Uint8List(waveformBuckets);
  final count = levels.length;
  if (count == 0) return peaks;
  for (var bucket = 0; bucket < waveformBuckets; bucket++) {
    final from = bucket * count ~/ waveformBuckets;
    final to = math.max(from + 1, (bucket + 1) * count ~/ waveformBuckets);
    peaks[bucket] = levels.sublist(from, to).reduce(math.max);
  }
  return peaks;
}
