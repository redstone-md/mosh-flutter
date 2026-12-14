import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/platform/ios_system_calls.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// How long an iPhone keeps Tor after Mosh leaves the screen. Stopping Tor
/// takes its circuits and onion services along, and a start needs most of
/// a minute before a contact reaches this phone again, so a user who
/// switched apps to copy a link or answer a message came back to a Tor
/// that had to begin anew, each time. Within the grace Tor is left as it
/// is: iOS suspends the process a few seconds after it left the screen and
/// resumes it with Tor still up.
final torBackgroundGraceProvider =
    Provider<Duration>((ref) => const Duration(seconds: 30));

/// The wall clock the grace is measured on. A timer does not run while iOS
/// has the process suspended, so the time away is read off the clock.
final torClockProvider = Provider<DateTime Function()>((ref) => DateTime.now);

/// Lets a phone run Tor while Mosh is on screen or handling a push
/// (MOSH-177). Android's waiting service knows both: a push opens a wake
/// window. The core itself keeps Tor up while Android waits in the
/// background with a chat that is reached only over Tor (ADR 0058). An iPhone has its lifecycle, so a push that starts the app
/// without a window counts until the app goes to the background, and a
/// call keeps Tor allowed in the background until it ends: one CallKit
/// shows, placed or answered on screen, or one a VoIP push woke it for.
/// An iPhone that leaves the screen keeps Tor for
/// [torBackgroundGraceProvider]; a return after a longer suspension starts
/// Tor anew, since its circuits did not survive. Desktops never take the
/// permission away.
final torForegroundProvider = Provider<void>((ref) {
  final bridge = ref.watch(bridgeFacadeProvider);
  bool? applied;
  void apply(bool allowed) {
    if (allowed == applied) return;
    applied = allowed;
    bridge.setTorAllowed(allowed: allowed).ignore();
  }

  final waiting = ref.watch(androidWaitingOwnerProvider);
  if (waiting != null) {
    final platform = waiting.platform;
    void changed() {
      final state = platform.state;
      if (state != null) apply(state.interactive || state.woken);
    }

    platform.addListener(changed);
    ref.onDispose(() => platform.removeListener(changed));
    changed();
  } else if (defaultTargetPlatform == TargetPlatform.iOS) {
    final calls = ref.watch(iosSystemCallsProvider);
    final phone = _IosTor(
      apply: apply,
      grace: ref.watch(torBackgroundGraceProvider),
      clock: ref.watch(torClockProvider),
      inCall: () => calls?.inCall.value ?? false,
    );
    final lifecycle = AppLifecycleListener(onStateChange: (_) => phone.look());
    calls?.inCall.addListener(phone.look);
    ref.onDispose(() {
      phone.dispose();
      lifecycle.dispose();
      calls?.inCall.removeListener(phone.look);
    });
    phone.look();
  }
});

/// An iPhone's say on Tor: allowed on screen and through a call, and for
/// the grace after Mosh left the screen.
class _IosTor {
  _IosTor({
    required this.apply,
    required this.grace,
    required this.clock,
    required this.inCall,
  });

  final void Function(bool allowed) apply;
  final Duration grace;
  final DateTime Function() clock;
  final bool Function() inCall;

  bool _shown = false;
  bool _allowed = false;

  /// When Mosh left the screen with Tor allowed, until the grace is over.
  DateTime? _left;
  Timer? _leaving;

  void _say(bool allowed) => apply(_allowed = allowed);

  /// Reads the lifecycle and the calls, and says what follows for Tor.
  void look() {
    final shown = _iosOnScreen(WidgetsBinding.instance.lifecycleState);
    final leftNow = _shown && !shown && _allowed;
    _shown = shown;
    if (shown) return _returned();
    if (leftNow) _left = clock();
    if (inCall()) return _say(true);
    final remaining =
        _left == null ? Duration.zero : grace - clock().difference(_left!);
    if (remaining > Duration.zero) {
      _leaving ??= Timer(remaining, () {
        _leaving = null;
        look();
      });
      return;
    }
    _forgetLeaving();
    _say(false);
  }

  /// Mosh is on screen again. A grace timer that was due and never ran
  /// means iOS had the process suspended past the grace: Tor's circuits
  /// did not survive that, so Tor starts anew.
  void _returned() {
    final stale = _leaving != null && clock().difference(_left!) >= grace;
    _forgetLeaving();
    if (stale) _say(false);
    _say(true);
  }

  void _forgetLeaving() {
    _leaving?.cancel();
    _leaving = null;
    _left = null;
  }

  void dispose() => _leaving?.cancel();
}

bool _iosOnScreen(AppLifecycleState? state) =>
    state != AppLifecycleState.paused && state != AppLifecycleState.hidden;
