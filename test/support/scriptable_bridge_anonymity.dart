part of 'scriptable_bridge.dart';

/// Tor and contact trust (MOSH-175), held in memory. Tor runs unless a test
/// seeds another status; trusting a contact changes the seeded session.
mixin _BridgeAnonymity on _ScriptableBridgeState {
  TorStatus _torStatus = const TorStatus(phase: TorPhase.running);
  bool _alwaysAnonymous = false;
  bool _maxAnonymousCalls = false;
  List<String> _torBridges = const [];
  List<String> _torBridgeTransports = const ['obfs4', 'webtunnel'];

  void seedTorStatus(TorStatus status) => _torStatus = status;
  void seedTorBridges(List<String> lines) => _torBridges = lines;
  void seedTorBridgeTransports(List<String> names) =>
      _torBridgeTransports = names;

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
  Future<List<String>> torBridges() =>
      runScripted(BridgeMethod.torBridges, const {}, () => _torBridges);

  @override
  Future<List<String>> torBridgeTransports() => runScripted(
      BridgeMethod.torBridgeTransports, const {}, () => _torBridgeTransports);

  @override
  Future<List<String>> setTorBridges({required String pasted}) =>
      runScripted(BridgeMethod.setTorBridges, {'pasted': pasted}, () {
        final lines = pasted.split('\n').map((line) => line.trim());
        return _torBridges = lines.where((line) => line.isNotEmpty).toList();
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
