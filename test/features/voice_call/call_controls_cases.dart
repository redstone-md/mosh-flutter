// The buttons a call offers, by phase and media, and what each press asks
// for: the decisions of CallControls, apart from the widgets drawing them.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/app/mosh_icons.dart';
import 'package:mosh/src/features/voice_call/call_button.dart';
import 'package:mosh/src/features/voice_call/call_controls.dart';
import 'package:mosh/src/features/voice_call/call_media_view.dart';
import 'package:mosh/src/features/voice_call/call_view_state.dart';

final _l = lookupAppLocalizations(const Locale('en'));

CallMediaView _media(
        {bool cameraRequested = false,
        bool cameraStarting = false,
        bool microphoneAvailable = true,
        List<CallDeviceView> inputs = const [
          CallDeviceView('mic', 'Microphone')
        ]}) =>
    CallMediaView(
        camera: cameraRequested,
        cameraRequested: cameraRequested,
        cameraStarting: cameraStarting,
        cameraFailed: false,
        remoteCamera: false,
        microphoneAvailable: microphoneAvailable,
        reconnecting: false,
        inputs: inputs,
        outputs: const [],
        cameras: const []);

CallViewState _call(CallViewPhase phase,
        {CallMediaView? media,
        bool muted = false,
        bool audioReady = true,
        bool busy = false}) =>
    CallViewState(
        sessionId: 'dm',
        callId: 'call',
        peer: 'Alice',
        phase: phase,
        muted: muted,
        audioReady: audioReady,
        busy: busy,
        media: media);

/// The controls of [call] with a devices dialog, and the actions their
/// presses asked for.
(CallControls, List<CallViewAction>) _controls(CallViewState call) {
  final actions = <CallViewAction>[];
  return (CallControls(call, _l, actions.add, devices: () {}), actions);
}

/// What a button shows: its tooltip, tone, switch state and whether it can
/// be pressed.
(String, CallTone, bool?, bool) _shown(CallControl control) =>
    (control.tooltip, control.tone, control.toggled, control.onPressed != null);

List<String> _tooltips(List<CallControl> controls) =>
    [for (final control in controls) control.tooltip];

void main() {
  group('CallControls', () {
    group('dock', () {
      test('an incoming call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.incoming, media: _media()));
        expect(_tooltips(controls.dock), ['Decline call', 'Accept call']);
      });

      test('an answer waiting for confirmation', () {
        final (controls, _) = _controls(_call(CallViewPhase.confirming));
        expect(_tooltips(controls.dock), ['Cancel call']);
      });

      test('an outgoing call before its media', () {
        final (controls, _) = _controls(_call(CallViewPhase.outgoing));
        expect(_tooltips(controls.dock), ['Cancel call']);
      });

      test('an outgoing call with media', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.outgoing, media: _media()));
        expect(_tooltips(controls.dock),
            ['Mute', 'Turn camera on', 'Call devices', 'Cancel call']);
      });

      test('an active call before its media', () {
        final (controls, _) = _controls(_call(CallViewPhase.active));
        expect(_tooltips(controls.dock), ['Mute', 'Hang up']);
      });

      test('an active call with media', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media()));
        expect(_tooltips(controls.dock),
            ['Mute', 'Turn camera on', 'Call devices', 'Hang up']);
      });

      test('an active call without a devices dialog', () {
        final controls = CallControls(
            _call(CallViewPhase.active, media: _media()), _l, (_) {});
        expect(_tooltips(controls.dock), ['Mute', 'Turn camera on', 'Hang up']);
      });
    });

    group('minimized', () {
      test('an incoming call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.incoming, media: _media()));
        expect(_tooltips(controls.minimized), ['Decline call', 'Accept call']);
      });

      test('an active call with media', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media()));
        expect(_tooltips(controls.minimized), ['Mute', 'Hang up']);
      });
    });

    group('microphone', () {
      test('a live microphone', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media()));
        expect(controls.microphone!.icon, MoshIcons.mic);
        expect(_shown(controls.microphone!),
            ('Mute', CallTone.neutral, true, true));
      });

      test('a muted microphone', () {
        final (controls, _) = _controls(
            _call(CallViewPhase.active, media: _media(), muted: true));
        expect(controls.microphone!.icon, MoshIcons.micOff);
        expect(_shown(controls.microphone!),
            ('Unmute', CallTone.lit, false, true));
      });

      test('a muted microphone the system refused', () {
        final (controls, _) = _controls(_call(CallViewPhase.active,
            media: _media(microphoneAvailable: false), muted: true));
        expect(_shown(controls.microphone!),
            ('Unmute', CallTone.lit, false, true));
      });

      test('a muted device without a microphone', () {
        final (controls, _) = _controls(_call(CallViewPhase.active,
            media: _media(inputs: const []), muted: true));
        expect(_shown(controls.microphone!),
            ('Unmute', CallTone.neutral, false, false));
      });

      test('audio not ready before the media', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, audioReady: false));
        expect(_shown(controls.microphone!),
            ('Mute', CallTone.neutral, true, false));
      });

      test('a busy call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media(), busy: true));
        expect(_shown(controls.microphone!),
            ('Mute', CallTone.neutral, true, false));
      });

      test('a press', () {
        final (controls, actions) =
            _controls(_call(CallViewPhase.active, media: _media()));
        controls.microphone!.onPressed!();
        expect(actions, [CallViewAction.mute]);
      });
    });

    group('camera', () {
      test('a camera that is off', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media()));
        expect(controls.camera!.icon, MoshIcons.videoOff);
        expect(_shown(controls.camera!),
            ('Turn camera on', CallTone.neutral, false, true));
      });

      test('a camera that is on', () {
        final (controls, _) = _controls(
            _call(CallViewPhase.active, media: _media(cameraRequested: true)));
        expect(controls.camera!.icon, MoshIcons.video);
        expect(_shown(controls.camera!),
            ('Turn camera off', CallTone.lit, true, true));
      });

      test('a camera that is starting', () {
        final (controls, _) = _controls(_call(CallViewPhase.active,
            media: _media(cameraRequested: true, cameraStarting: true)));
        expect(_shown(controls.camera!),
            ('Starting camera…', CallTone.lit, true, true));
      });

      test('a busy call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media(), busy: true));
        expect(_shown(controls.camera!),
            ('Turn camera on', CallTone.neutral, false, false));
      });

      test('a press', () {
        final (controls, actions) =
            _controls(_call(CallViewPhase.active, media: _media()));
        controls.camera!.onPressed!();
        expect(actions, [CallViewAction.camera]);
      });
    });

    group('devices', () {
      test('a busy call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.active, media: _media(), busy: true));
        expect(_shown(controls.devices!),
            ('Call devices', CallTone.neutral, null, false));
      });
    });

    group('end', () {
      test('a press on an incoming call', () {
        final (controls, actions) = _controls(_call(CallViewPhase.incoming));
        controls.end.onPressed!();
        expect(
            _shown(controls.end), ('Decline call', CallTone.end, null, true));
        expect(actions, [CallViewAction.decline]);
      });

      test('a press on a busy incoming call', () {
        final (controls, actions) =
            _controls(_call(CallViewPhase.incoming, busy: true));
        controls.end.onPressed!();
        expect(_shown(controls.end), ('Cancel call', CallTone.end, null, true));
        expect(actions, [CallViewAction.end]);
      });

      test('a press on an answer waiting for confirmation', () {
        final (controls, actions) = _controls(_call(CallViewPhase.confirming));
        controls.end.onPressed!();
        expect(_shown(controls.end), ('Cancel call', CallTone.end, null, true));
        expect(actions, [CallViewAction.end]);
      });

      test('a press on an active call', () {
        final (controls, actions) = _controls(_call(CallViewPhase.active));
        controls.end.onPressed!();
        expect(_shown(controls.end), ('Hang up', CallTone.end, null, true));
        expect(actions, [CallViewAction.end]);
      });
    });

    group('accept', () {
      test('a press', () {
        final (controls, actions) = _controls(_call(CallViewPhase.incoming));
        controls.accept!.onPressed!();
        expect(_shown(controls.accept!),
            ('Accept call', CallTone.accept, null, true));
        expect(actions, [CallViewAction.accept]);
      });

      test('a busy call', () {
        final (controls, _) =
            _controls(_call(CallViewPhase.incoming, busy: true));
        expect(_shown(controls.accept!),
            ('Accept call', CallTone.accept, null, false));
      });
    });
  });
}
