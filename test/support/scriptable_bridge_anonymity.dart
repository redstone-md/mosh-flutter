part of 'scriptable_bridge.dart';

/// Tor and contact trust (MOSH-175), held in memory. Tor runs unless a test
/// seeds another status; trusting a contact changes the seeded session.
mixin _BridgeAnonymity on _ScriptableBridgeState {
  TorStatus _torStatus = const TorStatus(phase: TorPhase.running);
  bool _alwaysAnonymous = false;
  bool _maxAnonymousCalls = false;

  void seedTorStatus(TorStatus status) => _torStatus = status;

  @override
  Future<TorStatus> torStatus() =>
      runScripted(BridgeMethod.torStatus, const {}, () => _torStatus);

  @override
  Future<void> setTorAllowed({required bool allowed}) =>
      runScripted(BridgeMethod.setTorAllowed, {'allowed': allowed}, () {});

  @override
  Future<bool> alwaysAnonymous() => runScripted(
      BridgeMethod.alwaysAnonymous, const {}, () => _alwaysAnonymous);

  @override
  Future<void> setAlwaysAnonymous({required bool enabled}) =>
      runScripted(BridgeMethod.setAlwaysAnonymous, {'enabled': enabled}, () {
        _alwaysAnonymous = enabled;
      });

  @override
  Future<bool> maxAnonymousCalls() => runScripted(
      BridgeMethod.maxAnonymousCalls, const {}, () => _maxAnonymousCalls);

  @override
  Future<void> setMaxAnonymousCalls({required bool enabled}) =>
      runScripted(BridgeMethod.setMaxAnonymousCalls, {'enabled': enabled}, () {
        _maxAnonymousCalls = enabled;
      });

  @override
  Future<SessionSnapshot> setContactTrusted(
          {required String sessionId, required bool trusted}) =>
      runScripted(BridgeMethod.setContactTrusted,
          {'sessionId': sessionId, 'trusted': trusted}, () {
        final session = conversations.sessions[sessionId]!;
        return conversations.sessions[sessionId] =
            copySessionSnapshot(session, trusted: trusted, anonymous: !trusted);
      });
}
