// VoiceRecording on its own: the recording behind the composer's voice row,
// from the press on the microphone to its send or its cancel.
//
// Driven through the real `record` plugin seam (VoiceRecorderProbe) on the
// test clock, with real files in a temporary cache. The composer's own
// tests keep one press per control; the outcomes of each action live here.
import 'dart:convert' show base64Encode;
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/src/features/shared/voice_composer_types.dart';
import 'package:mosh/src/features/shared/voice_recording.dart';

import '../../support/voice_recorder.dart';

const _busy = 'PlatformException(record, busy, null, null)';
const _noMuxer = 'Bad state: no muxer';

/// What the microphone at -6 dBFS reads as: 54 of 60 dB, of 255.
const _levelAt6dB = 230;

/// A recording on the probe's microphone; what it tells lands in [errors]
/// and [denials].
class _Setup {
  _Setup._(WidgetTester tester,
      {Directory? cache, VoiceSegmentJoin? join, bool inSight = true})
      : recorder = VoiceRecorderProbe(tester, cache: cache) {
    recording = VoiceRecording(
      inputDeviceId: () => null,
      join: join ?? joins.call,
      canCapture: () => inSight,
      onPermissionDenied: () => denials++,
      onError: (error) => errors.add('$error'),
    );
  }

  /// Hands the recording to a stand-in for the composer, which disposes
  /// it when the test unmounts it, before the test checks for live timers.
  static Future<_Setup> mount(WidgetTester tester,
      {Directory? cache, VoiceSegmentJoin? join, bool inSight = true}) async {
    final setup = _Setup._(tester, cache: cache, join: join, inSight: inSight);
    await tester.pumpWidget(_Owner(setup.recording));
    return setup;
  }

  final VoiceRecorderProbe recorder;
  final joins = VoiceJoinProbe();
  late final VoiceRecording recording;
  final errors = <String>[];
  var denials = 0;

  /// Starts the recording and lets it run for [length].
  Future<void> record(WidgetTester tester, Duration length) async {
    await recording.start();
    await tester.pump(length);
  }

  /// Records [length], pauses, and goes on recording for [more].
  Future<void> recordTwice(
      WidgetTester tester, Duration length, Duration more) async {
    await record(tester, length);
    await recording.pause();
    await recording.resume();
    await tester.pump(more);
  }
}

Never _unjoinable({required List<String> segments, required String output}) =>
    throw StateError('no muxer');

bool _exists(String path) => File(path).existsSync();

class _Owner extends StatefulWidget {
  const _Owner(this.recording);

  final VoiceRecording recording;

  @override
  State<_Owner> createState() => _OwnerState();
}

class _OwnerState extends State<_Owner> {
  @override
  void dispose() {
    widget.recording.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => const SizedBox();
}

void main() {
  group('VoiceRecording', () {
    group('start', () {
      testWidgets('a granted microphone', (tester) async {
        final setup = await _Setup.mount(tester);

        await setup.record(tester, const Duration(seconds: 2));

        expect(setup.recording.phase, VoiceRecordingPhase.recording);
        expect(setup.recording.elapsed, const Duration(seconds: 2));
        expect(setup.recorder.started, [endsWith('.m4a')]);
      });

      // macOS 0.9.3: the recorder creates no parent directory, so a missing
      // cache surfaced as errno 2 only when the clip was read for sending.
      testWidgets('a cache directory that does not exist yet', (tester) async {
        final base = Directory.systemTemp.createTempSync('mosh-voice-base');
        addTearDown(() => base.deleteSync(recursive: true));
        final cache = Directory('${base.path}/Caches/app.mosh.mosh');
        final setup = await _Setup.mount(tester, cache: cache);

        await setup.recording.start();

        expect(setup.errors, isEmpty);
        expect(setup.recorder.started,
            [startsWith('${cache.path}/mosh-voice/mosh-voice-')]);
      });

      testWidgets('a refused microphone', (tester) async {
        final setup = await _Setup.mount(tester);
        setup.recorder.allowed = false;

        await setup.recording.start();

        expect(setup.denials, 1);
        expect(setup.recording.phase, VoiceRecordingPhase.idle);
        expect(setup.recorder.started, isEmpty);
      });

      testWidgets('a composer out of sight', (tester) async {
        final setup = await _Setup.mount(tester, inSight: false);

        await setup.recording.start();

        expect(setup.recording.phase, VoiceRecordingPhase.idle);
        expect(setup.recorder.started, isEmpty);
      });

      testWidgets('a microphone that cannot start', (tester) async {
        final setup = await _Setup.mount(tester);
        setup.recorder.failStart = true;

        await setup.recording.start();

        expect(setup.errors, [_busy]);
        expect(setup.recording.phase, VoiceRecordingPhase.idle);
      });
    });

    group('pause', () {
      testWidgets('a running recording', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.record(tester, const Duration(seconds: 2));

        await setup.recording.pause();
        await tester.pump(const Duration(seconds: 5));

        expect(setup.recording.phase, VoiceRecordingPhase.paused);
        expect(setup.recording.elapsed, const Duration(seconds: 2));
        expect(setup.recording.clip, setup.recorder.started.single);
        expect(setup.recorder.recording, isFalse);
      });

      testWidgets('a piece that cannot be joined', (tester) async {
        final setup = await _Setup.mount(tester, join: _unjoinable);
        await setup.recordTwice(
            tester, const Duration(seconds: 2), const Duration(seconds: 1));

        await setup.recording.pause();

        expect(setup.errors, [_noMuxer]);
        expect(setup.recording.phase, VoiceRecordingPhase.paused);
        expect(setup.recording.elapsed, const Duration(seconds: 2));
        expect(setup.recording.clip, setup.recorder.started.first);
        expect(_exists(setup.recorder.started.last), isFalse);
      });
    });

    group('resume', () {
      testWidgets('a paused recording', (tester) async {
        final setup = await _Setup.mount(tester);

        await setup.recordTwice(
            tester, const Duration(seconds: 2), const Duration(seconds: 3));

        expect(setup.recording.phase, VoiceRecordingPhase.recording);
        expect(setup.recording.elapsed, const Duration(seconds: 5));
        expect(setup.recorder.started, hasLength(2));
      });

      testWidgets('a microphone that cannot start again', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.record(tester, const Duration(seconds: 2));
        await setup.recording.pause();
        setup.recorder.failStart = true;

        await setup.recording.resume();

        expect(setup.errors, [_busy]);
        expect(setup.recording.phase, VoiceRecordingPhase.paused);
        expect(setup.recording.elapsed, const Duration(seconds: 2));
        expect(setup.recording.clip, setup.recorder.started.single);
        expect(_exists(setup.recorder.started.single), isTrue);
      });
    });

    group('cancel', () {
      testWidgets('a running recording', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.record(tester, const Duration(seconds: 1));

        await setup.recording.cancel();

        expect(setup.recording.phase, VoiceRecordingPhase.idle);
        expect(setup.recorder.recording, isFalse);
        expect(_exists(setup.recorder.started.single), isFalse);
      });
    });

    group('finish', () {
      // Regression: the peaks were bucketed against the five-minute maximum,
      // so a short message drew its whole waveform as one bar.
      testWidgets('a recording of three seconds', (tester) async {
        final setup = await _Setup.mount(tester);
        setup.recorder.level = -6;
        await setup.record(tester, const Duration(seconds: 3));

        final voice = (await setup.recording.finish())!;

        expect((
          voice.path,
          voice.mime,
          voice.durationMs,
          voice.peaksBase64
        ), (
          setup.recorder.started.single,
          'audio/mp4',
          3000,
          base64Encode(List.filled(waveformBuckets, _levelAt6dB)),
        ));
        expect(setup.recording.phase, VoiceRecordingPhase.idle);
        expect(_exists(voice.path), isTrue);
      });

      testWidgets('a paused recording', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.record(tester, const Duration(seconds: 2));
        await setup.recording.pause();

        final voice = (await setup.recording.finish())!;

        expect((voice.path, voice.durationMs),
            (setup.recorder.started.single, 2000));
        expect(setup.joins.joined, isEmpty);
        expect(setup.recording.phase, VoiceRecordingPhase.idle);
      });

      testWidgets('a recording short of a second', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.record(tester, const Duration(milliseconds: 400));

        expect(await setup.recording.finish(), isNull);
        expect(setup.recording.phase, VoiceRecordingPhase.idle);
        expect(_exists(setup.recorder.started.single), isFalse);
      });

      testWidgets('a continued recording', (tester) async {
        final setup = await _Setup.mount(tester);
        await setup.recordTwice(
            tester, const Duration(seconds: 2), const Duration(seconds: 3));

        final voice = (await setup.recording.finish())!;

        expect(
            (voice.path, voice.durationMs), (setup.joins.outputs.single, 5000));
        expect(setup.joins.joined, [setup.recorder.started]);
        expect([for (final piece in setup.recorder.started) _exists(piece)],
            [false, false]);
      });

      testWidgets('a last piece that cannot be joined', (tester) async {
        final setup = await _Setup.mount(tester, join: _unjoinable);
        await setup.recordTwice(
            tester, const Duration(seconds: 2), const Duration(seconds: 1));

        expect(await setup.recording.finish(), isNull);
        expect(setup.errors, [_noMuxer]);
        expect(setup.recording.phase, VoiceRecordingPhase.paused);
        expect(setup.recording.elapsed, const Duration(seconds: 2));
      });
    });
  });
}
