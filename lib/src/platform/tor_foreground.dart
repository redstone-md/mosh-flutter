import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/platform/ios_system_calls.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// Lets a phone run Tor only while Mosh is on screen, waits in the
/// background or handles a push (MOSH-177). Android's waiting service knows
/// all three: an anonymous chat arrives over Tor alone, so Tor runs for as
/// long as background waiting does, and a push opens a wake window. An
/// iPhone is suspended in the background and has its lifecycle, so a push that starts the app
/// without a window counts until the app goes to the background, and a
/// call keeps Tor allowed in the background until it ends: one CallKit
/// shows, placed or answered on screen, or one a VoIP push woke it for.
/// Desktops never take the permission away.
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
      if (state == null) return;
      final waits = state.waitingEnabled && state.serviceRunning;
      apply(state.interactive || state.woken || waits);
    }

    platform.addListener(changed);
    ref.onDispose(() => platform.removeListener(changed));
    changed();
  } else if (defaultTargetPlatform == TargetPlatform.iOS) {
    final calls = ref.watch(iosSystemCallsProvider);
    void changed() =>
        apply(_iosOnScreen(WidgetsBinding.instance.lifecycleState) ||
            (calls?.inCall.value ?? false));
    final lifecycle = AppLifecycleListener(onStateChange: (_) => changed());
    calls?.inCall.addListener(changed);
    ref.onDispose(() {
      lifecycle.dispose();
      calls?.inCall.removeListener(changed);
    });
    changed();
  }
});

bool _iosOnScreen(AppLifecycleState? state) =>
    state != AppLifecycleState.paused && state != AppLifecycleState.hidden;
