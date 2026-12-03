import 'wake_client.dart';

/// Keeps an Android phone under the request handle its contact address's
/// link carries (ADR 0056, "Waking an owner phone"), so a message request
/// wakes it. Only a change of the address or of the phone's registration
/// reaches the service; a failed call is tried again on the next [sync].
class RequestWakeJoin {
  RequestWakeJoin({
    required this.service,
    required this.client,
    required this.current,
    required this.registration,
  });

  final Uri service;
  final WakeClient client;

  /// The secret the phone joins with; null while the account has no
  /// address on this device, which takes the phone out.
  final Future<String?> Function() current;

  /// The phone's stored wake registration.
  final Future<String?> Function() registration;

  (String, String?)? _joined;

  Future<void> sync() async {
    final stored = WakeRegistration.tryParse(await registration());
    if (stored == null || stored.service != service) return;
    final wanted = (stored.handle, await current());
    if (wanted == _joined) return;
    if (await client.joinRequests(stored, wanted.$2)) _joined = wanted;
  }
}

/// Revokes the request handles of contact addresses a reset replaced, so
/// their old links wake no phone, closed or not. Runs on every device with
/// a wake service: the one that reset, or a linked one that learned of it.
class RequestWakeRevoker {
  RequestWakeRevoker({
    required this.service,
    required this.client,
    required this.revocations,
    required this.revoked,
  });

  final Uri service;
  final WakeClient client;

  /// Secrets whose handles are still to be revoked, and the acknowledgement
  /// of one the service took; the rest are tried again on the next [sync].
  final Future<List<String>> Function() revocations;
  final Future<void> Function(String secret) revoked;

  Future<void> sync() async {
    for (final secret in await revocations()) {
      if (await client.revokeRequests(service, secret)) await revoked(secret);
    }
  }
}
