import 'dart:async';
import 'dart:io' show HttpException;

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/platform/ios_system_calls.dart';
import 'package:mosh/src/rust/api/wake.dart' as api;
import 'package:mosh/src/state/notifications_provider.dart';

import 'request_wake.dart';
import 'sync_every.dart';
import 'wake_client.dart';
import 'wake_previews.dart';
import 'wake_registration.dart';
import 'wake_sender.dart';

/// The build's wake service; null in a build without one.
final wakeServiceProvider = Provider<Uri?>(
    (ref) => kWakeServiceUrl.isEmpty ? null : Uri.parse(kWakeServiceUrl));

/// One client for every wake call of the process, closed with it.
final wakeClientProvider = Provider<WakeClient>((ref) {
  final client = WakeClient();
  ref.onDispose(client.close);
  return client;
});

/// The production sender: asks the runtimes every second. They wake
/// members only through this build's service, so a build without one
/// wakes nobody.
WakeSender? startWakeSender(Ref ref) {
  final service = ref.watch(wakeServiceProvider);
  if (service == null) return null;
  // Spelled as the phone announces it (WakeRegistrar).
  unawaited(api.setWakeService(service: service.toString()));
  final client = ref.watch(wakeClientProvider);
  final sender = WakeSender(
      take: api.takeWakeRequests,
      forget: (handle) => api.forgetWakeHandle(handle: handle),
      refused: (chat, handle) => api.wakeRefused(chat: chat, handle: handle),
      client: client);
  final sending = syncEvery(
      const Duration(seconds: 1), sender.send, _syncFailed('sending'));
  // Any device rotates the request handles a reset of the contact address
  // replaced; an Android phone also joins its own (_keepRegistered).
  final rotator = RequestWakeRotator(
      service: service,
      client: client,
      rotations: api.contactWakeRotations,
      rotated: (rotation) => api.contactWakeRotated(from: rotation.from),
      note: (problem) => api.noteWakeRegistration(problem: problem));
  final rotating = syncEvery(
      requestWakeInterval, rotator.sync, _syncFailed('request rotation'));
  ref.onDispose(() {
    sending.cancel();
    rotating.cancel();
  });
  return sender;
}

/// Writes a failed run of the wake sync named `sync` to the field log, by
/// error type only, as registration problems are; the log holds back a
/// failure that repeats every tick. A wake lost here is asked for again
/// with the next call or text, the rest on the next tick.
void Function(Object error) _syncFailed(String sync) => (error) => unawaited(api
    .noteWakeRegistration(problem: 'wake $sync failed: ${error.runtimeType}'));

/// This phone's side of waking: the iPhone's system calls, or Android's
/// push service; null elsewhere and in tests.
final wakeDeviceProvider =
    Provider<WakeDevice?>((ref) => ref.watch(iosSystemCallsProvider));

/// Keeps this phone registered with the build's wake service while the
/// process lives; does nothing elsewhere, without a service, or in a build
/// no push service wakes.
final wakeRegistrationProvider = Provider<void>((ref) {
  final device = ref.watch(wakeDeviceProvider);
  final service = ref.watch(wakeServiceProvider);
  if (device == null || service == null) return;
  final client = ref.watch(wakeClientProvider);
  var timers = const <Timer>[];
  var disposed = false;
  ref.onDispose(() {
    disposed = true;
    for (final timer in timers) {
      timer.cancel();
    }
    device.onTokens = null;
  });
  unawaited(device.wakeable().then((wakeable) {
    if (wakeable && !disposed) {
      timers = _keepRegistered(ref, device, service, client);
    }
  },
      onError: (Object error) => api.noteWakeRegistration(
          problem: 'push service unknown: ${error.runtimeType}')));
});

/// Registers now and whenever the tokens change, keeps the chats' preview
/// keys where the push's receiver reads them and, on Android, the phone
/// under its contact address's request handle; the timers that do the
/// latter are returned for disposal.
List<Timer> _keepRegistered(
    Ref ref, WakeDevice device, Uri service, WakeClient client) {
  final registrar = WakeRegistrar(
      service: service,
      device: device,
      client: client,
      announce: (service, handle) =>
          api.setWakeAddress(service: service, handle: handle));
  // Retried with the next launch or token change; until then contacts keep
  // the handle they have. The field log says why, without the service's
  // address or any token.
  Future<void> run() async {
    try {
      if (!await registrar.run()) {
        await api.noteWakeRegistration(problem: 'no push token yet');
      }
    } on HttpException catch (error) {
      await api.noteWakeRegistration(problem: error.message);
    } on Object catch (error) {
      await api.noteWakeRegistration(
          problem: 'registration failed: ${error.runtimeType}');
    }
  }

  // Message alerts show only with this permission.
  unawaited(ref.read(notificationsReadyProvider.future));
  device.onTokens = () => unawaited(run());
  unawaited(run());
  // Missed now, the next tick writes it; until then the receiver shows
  // "New message" for a chat whose key it lacks.
  final previews =
      WakePreviews(read: api.previewChats, save: device.savePreviews);
  final timers = [
    syncEvery(
        const Duration(seconds: 1), previews.sync, _syncFailed('previews')),
  ];
  // Only Android takes request wakes (ADR 0056); iOS has none.
  if (defaultTargetPlatform == TargetPlatform.android) {
    final join = RequestWakeJoin(
        service: service,
        client: client,
        current: api.contactRequestWakeSecret,
        registration: device.loadRegistration,
        note: (problem) => api.noteWakeRegistration(problem: problem));
    timers.add(
        syncEvery(requestWakeInterval, join.sync, _syncFailed('request join')));
  }
  return timers;
}
