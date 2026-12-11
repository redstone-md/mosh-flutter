import 'dart:async';

import 'package:app_links/app_links.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;
import 'package:flutter/scheduler.dart' show SchedulerBinding;

import 'package:mosh/src/deeplink/join_link_gate.dart';
import 'package:mosh/src/routing/app_router.dart';
import 'package:mosh/src/features/diagnostics/app_log.dart';

/// Handle returned by [startMoshDeepLinkIntake]; cancel it (e.g. in tests)
/// to stop the subscription and clear the replay buffer.
class MoshDeepLinkIntake {
  MoshDeepLinkIntake._(this._subscription);

  final StreamSubscription<Uri> _subscription;
  bool _disposed = false;

  /// Stops listening and releases the subscription. Idempotent.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _gate.dropHeld();
    _subscription.cancel();
  }
}

/// Which links open /join, and the one held until the first frame. Module-
/// level so the post-frame replay closure reads it without capturing `this`.
final _gate = JoinLinkGate();

/// Resets the module-level intake state. Intended for tests that pump a
/// fresh app + intake and need a clean slate (the post-frame flag and the
/// pending-URI buffer are process-global). Production code never calls this.
@visibleForTesting
void resetMoshDeepLinkIntakeStateForTest() {
  _gate.reset();
  _activeIntake?.dispose();
  _activeIntake = null;
}

/// Starts the `mosh://` deep-link intake. Call once from main() AFTER
/// RustLib.init() and the Windows scheme registration and BEFORE runApp,
/// so the stream subscription is in place to receive the cold-start
/// initial link (which app_links delivers shortly after runApp builds the
/// first frame).
///
/// Subscribes to [linkStream] (default: `AppLinks().uriLinkStream`). For
/// each Uri the [JoinLinkGate] accepts (scheme 'mosh'), navigates to
/// [AppRoutes.join] carrying the raw URI string as `extra` (the /join
/// route builder seeds the InvitePasteScreen text field from it). URIs
/// with any other scheme are ignored (ADR 0015: single mosh:// scheme).
///
/// Returns a [MoshDeepLinkIntake] whose lifetime bounds the subscription;
/// in production it lives for the whole process, so the handle is usually
/// discarded. Tests keep the handle so they can dispose the intake. The
/// module retains the most recent handle so a re-run of `main()` (Flutter
/// hot restart) disposes the previous subscription before starting a new
/// one — otherwise the old listener would leak and double-navigate.
/// The optional [linkStream] is the single test seam: tests inject a
/// `StreamController<Uri>` so they can push a `mosh://` URI without the
/// Windows app_links plugin (which is absent under `flutter test`).
/// Production calls omit it and get the real app_links stream.
MoshDeepLinkIntake startMoshDeepLinkIntake({Stream<Uri>? linkStream}) {
  // Hot-restart re-runs main(); dispose any prior intake so its listener
  // does not leak and double-navigate on the next warm link.
  _activeIntake?.dispose();
  _activeIntake = null;
  // Default to the app_links singleton stream (factory singleton, 7.2.1).
  final source = linkStream ?? AppLinks().uriLinkStream;
  final subscription = source.listen(
    _handleLink,
    onError: (Object e) =>
        appLog(AppLogLevel.warn, 'deep-link stream error: ${e.runtimeType}'),
  );
  // Mark the router ready on the first frame. Any link that arrived before
  // this point is held by the gate and replayed here once.
  SchedulerBinding.instance.addPostFrameCallback((_) {
    final held = _gate.routerReady();
    if (held != null) _goJoin(held);
  });
  final intake = MoshDeepLinkIntake._(subscription);
  _activeIntake = intake;
  return intake;
}

/// The most recent intake handle, retained module-side so a re-run of
/// `main()` (hot restart) can dispose the previous subscription before
/// starting a new one. Production sets it once; tests reset it via
/// [resetMoshDeepLinkIntakeStateForTest].
MoshDeepLinkIntake? _activeIntake;

/// Route a single incoming link to /join, or let the gate hold it until the
/// first frame (the narrow cold-start race).
void _handleLink(Uri uri) {
  final join = _gate.receive(uri);
  if (join != null) _goJoin(join);
}

/// Navigate to /join carrying the raw URI string as `extra`. The /join
/// route builder reads state.extra and seeds InvitePasteScreen.
void _goJoin(String inviteUri) {
  try {
    appRouter.go(AppRoutes.join, extra: inviteUri);
  } catch (e) {
    // Never let a navigation failure crash the link stream listener.
    appLog(AppLogLevel.warn, 'failed to navigate to /join: ${e.runtimeType}');
  }
}
