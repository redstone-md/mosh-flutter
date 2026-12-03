import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:mosh/src/rust/api/wake.dart';

import 'wake_client.dart';

/// Sends the wakes the DM and group runtimes ask for: a call ringing a
/// contact's iPhone that is away, or texts waiting for a member's. Runs on
/// every platform, in the app's process. A handle the service no longer
/// knows for calls is dropped; a phone may lack only the alert token texts
/// use. A texts wake refused on every try hands its texts back for the next
/// one. A message request's wake of a contact address's phones is sent
/// once. The runtimes ask only for wakes through the build's own service.
class WakeSender {
  WakeSender(
      {required this.take,
      required this.forget,
      required this.refused,
      required WakeClient client})
      : _client = client;

  final Future<List<WakeRequest>> Function() take;
  final Future<void> Function(String handle) forget;

  /// A texts wake for `chat` to `handle` was refused on every try.
  final Future<void> Function(String chat, String handle) refused;
  final WakeClient _client;
  // Refused wakes and the tries each has left: the runtime asks for a wake
  // once, so a service that was briefly unreachable must be asked again.
  final _retry = <WakeRequest, int>{};

  /// Takes what is waiting, with the wakes refused before, and sends it,
  /// one wake after another.
  Future<void> send() async {
    for (final request in {..._retry.keys, ...await take()}) {
      final outcome = await _client.wake(request);
      debugPrint('wake ${request.kind.name}: ${outcome.name}');
      final left = (_retry.remove(request) ?? _tries) - 1;
      switch ((request.kind, outcome, request.chat)) {
        // The runtime paces request wakes and the service limits them per
        // handle, so one refused is not asked again here.
        case (WakeKind.request, _, _):
          break;
        case (_, WakeOutcome.refused, _) when left > 0:
          _retry[request] = left;
        case (WakeKind.message, WakeOutcome.refused, final String chat):
          await refused(chat, request.handle);
        case (WakeKind.call, WakeOutcome.forgotten, _):
          await forget(request.handle);
        default:
          break;
      }
    }
  }
}

/// How often a refused wake is sent: once a round for a few seconds.
const _tries = 5;

/// Runs `sync` every `interval`, one run at a time. A failed run goes to
/// `failed` and is left to the next tick.
Timer syncEvery(Duration interval, Future<void> Function() sync,
    void Function(Object error) failed) {
  var running = false;
  return Timer.periodic(interval, (_) async {
    if (running) return;
    running = true;
    try {
      await sync();
    } on Object catch (error) {
      failed(error);
    } finally {
      running = false;
    }
  });
}

/// The process's sender; null where nothing sends wakes (tests).
final wakeSenderProvider = Provider<WakeSender?>((ref) => null);
