import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// How often production asks the core whether the VPN blocks the bypass.
const Duration kVpnBypassBlockedInterval = Duration(seconds: 10);

/// The cadence [vpnBypassBlockedProvider] re-reads at, or null to read only
/// on demand. Defaults to null so `flutter test` never inherits a live
/// timer; the production root binds [kVpnBypassBlockedInterval].
final vpnBypassBlockedIntervalProvider = Provider<Duration?>((ref) => null);

/// Whether VPN bypass is on and the VPN appears to block it, which is what
/// a kill switch does. The core decides; this only carries its answer to the
/// screens. It starts as "not blocked" and an unreadable answer changes
/// nothing: a warning must be true.
final vpnBypassBlockedProvider =
    NotifierProvider<VpnBypassBlocked, bool>(VpnBypassBlocked.new);

class VpnBypassBlocked extends Notifier<bool> {
  @override
  bool build() {
    final interval = ref.watch(vpnBypassBlockedIntervalProvider);
    if (interval != null) {
      final timer = Timer.periodic(interval, (_) => refresh());
      ref.onDispose(timer.cancel);
    }
    return false;
  }

  Future<void> refresh() async {
    final startedUnder = ref;
    // Callers include initState: the answer must land after the build that
    // asked, even when the bridge fails before its first await.
    await Future<void>.value();
    if (!startedUnder.mounted) return;
    try {
      final blocked = await ref.read(bridgeFacadeProvider).vpnBypassBlocked();
      if (startedUnder.mounted) state = blocked;
    } catch (_) {
      // Keep the last answer: a failed read is neither a block nor its end,
      // and flipping on it would announce the same block twice.
    }
  }
}
