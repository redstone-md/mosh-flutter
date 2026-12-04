import 'dart:async' show Timer;

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/rust/private_dm_runtime/transport/tor/status.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// How often a Tor that is not running yet is asked again.
const torRecheck = Duration(seconds: 5);

/// Whether Tor runs (MOSH-175). It starts when something needs it and can
/// fail on the way or come up late, so it is read again every [torRecheck]
/// until it runs. A failed read is shown as it is, not retried.
final torStatusProvider = FutureProvider.autoDispose<TorStatus>((ref) async {
  final status = await ref.watch(bridgeFacadeProvider).torStatus();
  if (status.phase != TorPhase.running) {
    final recheck = Timer(torRecheck, ref.invalidateSelf);
    ref.onDispose(recheck.cancel);
  }
  return status;
}, retry: (_, __) => null);

/// The "always anonymous" switch as last saved; the switch invalidates it.
final alwaysAnonymousProvider = FutureProvider.autoDispose<bool>(
    (ref) => ref.watch(bridgeFacadeProvider).alwaysAnonymous(),
    retry: (_, __) => null);
