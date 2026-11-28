import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/app/mosh_dimensions.dart' show MoshControl;
import 'package:mosh/src/state/audio_device_picks_provider.dart';
import 'package:mosh/src/state/camera_device_picks_provider.dart';
import 'package:mosh/src/state/native_call_owner_provider.dart';
import 'package:mosh/src/state/voice_call_orchestrator_provider.dart';

/// Keeps a running call on the devices picked in settings: a pick that
/// changes there switches the call's device as its own selectors do. Watched
/// by the page where the picks are made, the only place they change.
final callDevicePicksProvider = Provider.autoDispose<void>((ref) {
  void switchTo(
      Future<void> Function(VoiceCallOrchestratorNotifier call) device) {
    final sessionId = ref.read(nativeCallOwnerProvider)?.session?.sessionId;
    if (sessionId == null) return;
    unawaited(
        device(ref.read(voiceCallOrchestratorProvider(sessionId).notifier)));
  }

  // A phone's call takes the microphone of its audio route, so the pick
  // there is for recordings alone, and a phone has no camera to pick.
  final phone = MoshControl.touch(defaultTargetPlatform);
  ref.listen(audioDevicePicksProvider, (previous, next) {
    if (!phone && previous?.inputDeviceId != next.inputDeviceId) {
      switchTo((call) => call.selectInput(next.inputDeviceId));
    }
    if (previous?.outputDeviceId != next.outputDeviceId) {
      switchTo((call) => call.selectOutput(next.outputDeviceId));
    }
  });
  if (phone) return;
  ref.listen(defaultCameraProvider,
      (_, next) => switchTo((call) => call.selectCamera(next)));
});
