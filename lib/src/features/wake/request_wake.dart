import 'dart:async';

import 'package:mosh/src/rust/contact_address/wake_rotations.dart';

import 'wake_client.dart';

/// How often the contact address's request wake is brought in step with
/// the service; only changes make requests.
const requestWakeInterval = Duration(seconds: 10);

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

/// Keeps an Android phone under the request handle its contact address's
/// link carries (ADR 0056, "Waking an owner phone"), so a message request
/// wakes it. Only a change of the address or of the phone's registration
/// reaches the service; a failed call is tried again on the next [sync].
/// The phone never leaves a handle from here: a reset rotates the handle's
/// phones onto the new one at the service.
class RequestWakeJoin {
  RequestWakeJoin({
    required this.service,
    required this.client,
    required this.current,
    required this.registration,
    required this.note,
  });

  final Uri service;
  final WakeClient client;

  /// The secret the phone joins with; null while the account has no
  /// address on this device. Throws while the runtime cannot say yet,
  /// which leaves the phone where it is until the next [sync].
  final Future<String?> Function() current;

  /// The phone's stored wake registration.
  final Future<String?> Function() registration;

  /// Writes a problem to the field log, without a handle or a secret.
  final Future<void> Function(String problem) note;

  ({String device, String secret})? _joined;
  ({String device, String secret})? _retired;

  Future<void> sync() async {
    final stored = WakeRegistration.tryParse(await registration());
    if (stored == null || stored.service != service) return;
    final secret = await current();
    if (secret == null) return;
    final wanted = (device: stored.handle, secret: secret);
    if (wanted == _joined) return;
    switch (await client.joinRequest(stored, secret)) {
      case RequestOutcome.accepted:
        _joined = wanted;
      // The phone holds a secret a reset retired; the next sync of the
      // address brings the new one.
      case RequestOutcome.retired when wanted != _retired:
        _retired = wanted;
        await note('request handle retired by a reset');
      case RequestOutcome.retired || RequestOutcome.failed:
        break;
    }
  }
}

/// Rotates the request handles of contact addresses a reset replaced onto
/// the current address's, so their old links wake no phone and the phones
/// under them, closed or not, move over. Runs on every device with a wake
/// service: the one that reset, or a linked one that learned of it.
class RequestWakeRotator {
  RequestWakeRotator({
    required this.service,
    required this.client,
    required this.rotations,
    required this.rotated,
    required this.note,
  });

  final Uri service;
  final WakeClient client;

  /// Rotations still to be sent, and the acknowledgement of one the
  /// service took; the rest are tried again on the next [sync].
  final Future<List<WakeRotation>> Function() rotations;
  final Future<void> Function(WakeRotation rotation) rotated;

  /// Writes a problem to the field log, without a handle or a secret.
  final Future<void> Function(String problem) note;

  /// Rotations the service refused because their target was retired. Each
  /// stays queued and goes out again once the address it targets changes,
  /// as it does after this device merges a linked device's newer address.
  final _refused = <WakeRotation>{};

  Future<void> sync() async {
    for (final rotation in await rotations()) {
      if (_refused.contains(rotation)) continue;
      switch (await client.rotateRequest(service, rotation)) {
        case RequestOutcome.accepted:
          await rotated(rotation);
        case RequestOutcome.retired:
          _refused.add(rotation);
          await note('request handle rotation refused: the address was reset');
        case RequestOutcome.failed:
          break;
      }
    }
  }
}
