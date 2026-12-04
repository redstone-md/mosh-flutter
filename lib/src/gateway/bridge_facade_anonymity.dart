part of 'bridge_facade.dart';

/// Anonymity in DMs (MOSH-175): whether Tor runs, the "always anonymous"
/// switch, and which contacts are trusted with the direct path.
mixin AnonymityBridge {
  Future<TorStatus> torStatus() => anonymity_api.torStatus();

  /// A file read, so the settings screen can show it before any chat exists.
  Future<bool> alwaysAnonymous() => anonymity_api.alwaysAnonymous();

  Future<void> setAlwaysAnonymous({required bool enabled}) =>
      anonymity_api.setAlwaysAnonymous(enabled: enabled);

  Future<SessionSnapshot> setContactTrusted(
          {required String sessionId, required bool trusted}) =>
      anonymity_api.setContactTrusted(sessionId: sessionId, trusted: trusted);
}
