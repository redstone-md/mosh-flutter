import 'package:mosh/src/deeplink/mosh_url_scheme_windows.dart';

/// Decides when an incoming link opens /join. Only `mosh://` links count
/// (ADR 0015: a single scheme). A link that arrives before the router's
/// first frame is held, and [routerReady] hands it over once.
class JoinLinkGate {
  /// The link to open once the router is ready. Only the latest is kept.
  String? _held;

  /// True once the first frame has run and the router takes navigation.
  bool _ready = false;

  /// The invite to open now for [uri], or null: when it is not a `mosh://`
  /// link, or when the router is not ready yet and the link is held.
  String? receive(Uri uri) {
    if (uri.scheme != kMoshUrlScheme) return null;
    final value = uri.toString();
    if (_ready) return value;
    _held = value;
    return null;
  }

  /// Marks the router ready and returns the held link to open, if any.
  String? routerReady() {
    _ready = true;
    final held = _held;
    _held = null;
    return held;
  }

  /// Drops a held link; the router stays as ready as it was.
  void dropHeld() => _held = null;

  /// Back to the state before the first frame, with nothing held.
  void reset() {
    _held = null;
    _ready = false;
  }
}
