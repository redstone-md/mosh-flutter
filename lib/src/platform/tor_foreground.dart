import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'package:mosh/src/features/background/android_waiting_owner.dart';
import 'package:mosh/src/state/gateway_provider.dart' show bridgeFacadeProvider;

/// Lets a phone run Tor only while Mosh is on screen or handling a push
/// (MOSH-177). Android's waiting service knows both: a push opens a wake
/// window. An iPhone has only its lifecycle, so a push that starts the app
/// without a window counts until the app goes to the background. Desktops
/// never take the permission away.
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
    final lifecycle = AppLifecycleListener(
        onStateChange: (state) => apply(_iosMayRunTor(state)));
    ref.onDispose(lifecycle.dispose);
    apply(_iosMayRunTor(WidgetsBinding.instance.lifecycleState));
  }
});

bool _iosMayRunTor(AppLifecycleState? state) =>
    state != AppLifecycleState.paused && state != AppLifecycleState.hidden;
