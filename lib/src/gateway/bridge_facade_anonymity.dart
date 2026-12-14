part of 'bridge_facade.dart';

/// Anonymity in DMs (MOSH-175): whether Tor runs, the "always anonymous"
/// switch, and which contacts are trusted with the direct path.
mixin AnonymityBridge {
  Future<TorStatus> torStatus() => anonymity_api.torStatus();

  /// Whether a phone may run Tor now; see `torForegroundProvider`.
  Future<void> setTorAllowed({required bool allowed}) =>
      anonymity_api.setTorAllowed(allowed: allowed);

  /// A file read, so the settings screen can show it before any chat exists.
  Future<bool> alwaysAnonymous() => anonymity_api.alwaysAnonymous();

  Future<void> setAlwaysAnonymous({required bool enabled}) =>
      anonymity_api.setAlwaysAnonymous(enabled: enabled);

  /// Anonymous calls over three relays of distinct operators (MOSH-179).
  Future<bool> maxAnonymousCalls() => anonymity_api.maxAnonymousCalls();

  Future<void> setMaxAnonymousCalls({required bool enabled}) =>
      anonymity_api.setMaxAnonymousCalls(enabled: enabled);

  /// The saved Tor bridge lines; none means Tor is entered directly.
  Future<List<String>> torBridges() => tor_bridges_api.torBridges();

  /// The transports a bridge line may use in this build, by name.
  Future<List<String>> torBridgeTransports() =>
      tor_bridges_api.torBridgeTransports();

  /// Saves the bridge lines in [pasted] in place of the saved ones and
  /// gives them back; a refused line throws `line N: reason`.
  Future<List<String>> setTorBridges({required String pasted}) =>
      tor_bridges_api.setTorBridges(pasted: pasted);

  Future<SessionSnapshot> setContactTrusted(
          {required String sessionId, required bool trusted}) =>
      anonymity_api.setContactTrusted(sessionId: sessionId, trusted: trusted);
}
