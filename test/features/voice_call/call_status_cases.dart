// What a call says about itself: how it is going, the notice over its
// buttons and the one line a minimized call has for both.
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/shared/mosh_notice.dart';
import 'package:mosh/src/features/voice_call/call_media_view.dart';
import 'package:mosh/src/features/voice_call/call_status.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';

final _l = lookupAppLocalizations(const Locale('en'));

/// 65 seconds after the call's start at 1000 ms.
const _now = 66000;
const _figures = [FontFeature.tabularFigures()];

CallMediaView _media(
        {bool reconnecting = false,
        bool cameraFailed = false,
        bool microphoneAvailable = true}) =>
    CallMediaView(
        camera: false,
        cameraRequested: false,
        cameraStarting: false,
        cameraFailed: cameraFailed,
        remoteCamera: false,
        microphoneAvailable: microphoneAvailable,
        reconnecting: reconnecting,
        inputs: const [],
        outputs: const [],
        cameras: const []);

CallViewState _call(
        {CallViewPhase phase = CallViewPhase.active,
        bool muted = false,
        bool audioReady = true,
        bool audioFailed = false,
        bool occupancyConflict = false,
        String? error,
        CallMediaView? media}) =>
    CallViewState(
        sessionId: 'dm',
        callId: 'call',
        peer: 'Alice',
        phase: phase,
        startedAtMs: 1000,
        muted: muted,
        audioReady: audioReady,
        audioFailed: audioFailed,
        occupancyConflict: occupancyConflict,
        error: error,
        media: media);

(String, MoshNoticeTone)? _notice(CallViewState call) =>
    switch (callNotice(call, _l)) {
      final notice? => (notice.text, notice.tone),
      null => null,
    };

(String, MoshNoticeTone?, List<FontFeature>?) _line(CallViewState call) {
  final line = callLine(call, _l, _now, _figures);
  return (line.text, line.tone, line.fontFeatures);
}

void main() {
  group('callLabel', () {
    test('an incoming call', () {
      expect(callLabel(CallViewPhase.incoming, _l), 'Incoming call');
    });

    test('an answer waiting for confirmation is still the incoming call', () {
      expect(callLabel(CallViewPhase.confirming, _l), 'Incoming call');
    });

    test('an outgoing call', () {
      expect(callLabel(CallViewPhase.outgoing, _l), 'Outgoing call');
    });

    test('an active call', () {
      expect(callLabel(CallViewPhase.active, _l), 'Active call');
    });
  });

  group('callStatus', () {
    test('an incoming call', () {
      expect(callStatus(_call(phase: CallViewPhase.incoming), _l, _now),
          'Incoming voice call');
    });

    test('an answer waiting for confirmation', () {
      expect(callStatus(_call(phase: CallViewPhase.confirming), _l, _now),
          'Waiting for confirmation…');
    });

    test('an outgoing call', () {
      expect(callStatus(_call(phase: CallViewPhase.outgoing), _l, _now),
          'Calling…');
    });

    test('an outgoing call whose audio failed', () {
      expect(
          callStatus(_call(phase: CallViewPhase.outgoing, audioFailed: true),
              _l, _now),
          'Audio unavailable');
    });

    test('an active call', () {
      expect(callStatus(_call(), _l, _now), '1:05');
    });

    test('an active call whose start is still ahead of the clock', () {
      expect(callStatus(_call(), _l, 0), '0:00');
    });

    test('a muted call without the muted line', () {
      expect(callStatus(_call(muted: true), _l, _now), '1:05');
    });

    test('a muted call', () {
      expect(callStatus(_call(), _l, _now, muted: true), '1:05, muted');
    });

    test('an active call connecting its audio', () {
      expect(callStatus(_call(audioReady: false), _l, _now),
          '1:05, connecting audio…');
    });

    test('a muted call connecting its audio', () {
      expect(callStatus(_call(audioReady: false), _l, _now, muted: true),
          '1:05, muted, connecting audio…');
    });

    test('a call reconnecting before its audio is ready', () {
      expect(
          callStatus(
              _call(audioReady: false, media: _media(reconnecting: true)),
              _l,
              _now),
          '1:05, reconnecting…');
    });

    test('a muted call reconnecting', () {
      expect(
          callStatus(_call(media: _media(reconnecting: true)), _l, _now,
              muted: true),
          '1:05, muted, reconnecting…');
    });
  });

  group('callNotice', () {
    test('a call with nothing to say', () {
      expect(_notice(_call(media: _media())), isNull);
    });

    test('an error', () {
      expect(_notice(_call(error: 'Signaling failed')),
          ('Signaling failed', MoshNoticeTone.error));
    });

    test('an error beside every warning', () {
      expect(
          _notice(_call(
              error: 'Signaling failed',
              occupancyConflict: true,
              media: _media(cameraFailed: true, microphoneAvailable: false))),
          ('Signaling failed', MoshNoticeTone.error));
    });

    test('calls on different devices beside a failed camera', () {
      expect(
          _notice(_call(
              occupancyConflict: true, media: _media(cameraFailed: true))),
          (
            'Calls are active on different devices. New calls are '
                'unavailable until they end.',
            MoshNoticeTone.warning
          ));
    });

    test('a failed camera beside a missing microphone', () {
      expect(
          _notice(_call(
              media: _media(cameraFailed: true, microphoneAvailable: false))),
          (
            'Camera unavailable. Voice remains available.',
            MoshNoticeTone.warning
          ));
    });

    test('an active call without a microphone', () {
      expect(_notice(_call(media: _media(microphoneAvailable: false))), (
        'Microphone unavailable. You can still listen.',
        MoshNoticeTone.warning
      ));
    });

    test('an outgoing call without a microphone', () {
      expect(
          _notice(_call(
              phase: CallViewPhase.outgoing,
              media: _media(microphoneAvailable: false))),
          isNull);
    });
  });

  group('callLine', () {
    test('an active call', () {
      expect(_line(_call()), ('1:05', null, _figures));
    });

    test('a muted call', () {
      expect(_line(_call(muted: true)), ('1:05, muted', null, _figures));
    });

    test('a call whose audio failed', () {
      expect(_line(_call(audioFailed: true, muted: true)),
          ('Audio unavailable', MoshNoticeTone.error, null));
    });

    test('a warning in place of the time', () {
      expect(_line(_call(muted: true, media: _media(cameraFailed: true))), (
        'Camera unavailable. Voice remains available.',
        MoshNoticeTone.warning,
        null
      ));
    });

    test('an error in place of failed audio', () {
      expect(_line(_call(audioFailed: true, error: 'Signaling failed')),
          ('Signaling failed', MoshNoticeTone.error, null));
    });
  });
}
