// Pure tests for the rows of the diagnostics groups
// (lib/src/features/diagnostics/diagnostics_rows.dart), built with the real
// English localizations. The widgets that list them keep one rendering test
// each in diagnostics_sections_cases.dart and mesh_diagnostics_cases.dart.
import 'package:flutter_test/flutter_test.dart';

import 'package:mosh/l10n/app_localizations_en.dart';
import 'package:mosh/src/features/diagnostics/diagnostics_rows.dart';
import 'package:mosh/src/rust/api/diagnostics.dart' show MossLibraryInfo;
import 'package:mosh/src/rust/conversation/mesh.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/rust/private_dm_runtime/transport.dart';

final _l = AppLocalizationsEn();

const String _peerId =
    'cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd';

SessionSnapshot _session({
  String peerDisplayName = 'alice',
  DmSessionState state = DmSessionState.connected,
  PeerTransport transport = PeerTransport.direct,
  String? peerAccountId = _peerId,
  ConnectOutcome? lastConnectOutcome = ConnectOutcome.requested,
}) =>
    SessionSnapshot(
      inviteAvailable: false,
      sessionId: 'sess-1234567890abcdef',
      meshId: 'mesh-1',
      role: 'initiator',
      displayName: 'me',
      peerDisplayName: peerDisplayName,
      state: state,
      transport: transport,
      peerAccountId: peerAccountId,
      lastConnectOutcome: lastConnectOutcome,
      inviteUri: null,
      fingerprint: 'AABB',
      messages: const [],
      attachments: const [],
      mesh: null,
      events: const [],
      pendingCall: null,
      outgoingCall: null,
      activeCall: null,
    );

MeshInfo _mesh({
  String advertisedAddr = '203.0.113.7:4242',
  List<String> channels = const ['mosh-dev', 'mosh-ops'],
}) =>
    MeshInfo(
      meshId: 'mesh-0123456789abcdef',
      listenPort: 4242,
      advertisedAddr: advertisedAddr,
      peerCount: 5,
      directPeerCount: 2,
      relayedPeerCount: 3,
      relayCapablePeerCount: 1,
      relaySessionCount: 0,
      relayRouteCount: 4,
      knownPeerCount: 9,
      channels: channels,
      natType: 'full-cone',
      supernodeReady: true,
      publicKey: 'pk-0123456789abcdef',
      peerDetails: const [],
    );

/// The rows of [_mesh] with its defaults, before any library row.
const _meshDefaultRows = [
  ('Advertised', '203.0.113.7:4242'),
  ('Listen port', '4242'),
  ('Known peers', '9'),
  ('Relay routes', '4'),
  ('Channels', '2'),
  ('Mesh id', 'mesh-0123456789abcdef'),
  ('Public key', 'pk-0123456789abcdef'),
];

void main() {
  group('sessionDetailRows', () {
    test('a connected direct session', () {
      expect(sessionDetailRows(_l, _session()), [
        ('Peer', 'alice'),
        ('MLS state', 'Connected'),
        ('Transport', 'direct'),
        ('Peer id', 'cdcdcdcd…cdcd'),
        ('Last connect', 'requested, moss is dialing'),
        ('Role', 'initiator'),
        ('Display', 'me'),
        ('Session', 'sess-1234567890abcdef'),
      ]);
    });

    test('a relayed session', () {
      final session = _session(transport: PeerTransport.relayed);
      expect(sessionDetailRows(_l, session), [
        ('Peer', 'alice'),
        ('MLS state', 'Connected'),
        ('Transport', 'relayed'),
        ('Peer id', 'cdcdcdcd…cdcd'),
        ('Last connect', 'requested, moss is dialing'),
        ('Role', 'initiator'),
        ('Display', 'me'),
        ('Session', 'sess-1234567890abcdef'),
      ]);
    });

    test('a pending session with no peer yet', () {
      final session = _session(
        state: DmSessionState.pending,
        transport: PeerTransport.none,
        peerAccountId: null,
        lastConnectOutcome: null,
        peerDisplayName: '',
      );
      expect(sessionDetailRows(_l, session), [
        ('Peer', 'unknown'),
        ('MLS state', 'Waiting for your contact'),
        ('Transport', 'no path yet'),
        ('Peer id', 'not yet known'),
        ('Last connect', 'not requested yet'),
        ('Role', 'initiator'),
        ('Display', 'me'),
        ('Session', 'sess-1234567890abcdef'),
      ]);
    });

    test('an offline contact whose last connect failed', () {
      final session = _session(
        state: DmSessionState.handshaking,
        transport: PeerTransport.none,
        lastConnectOutcome: ConnectOutcome.failed,
      );
      expect(sessionDetailRows(_l, session), [
        ('Peer', 'alice'),
        ('MLS state', 'Contact is offline'),
        ('Transport', 'no path yet'),
        ('Peer id', 'cdcdcdcd…cdcd'),
        ('Last connect', 'moss refused the request, retrying'),
        ('Role', 'initiator'),
        ('Display', 'me'),
        ('Session', 'sess-1234567890abcdef'),
      ]);
    });
  });

  group('meshRows', () {
    test('a mesh with every field set and no library read', () {
      expect(meshRows(_l, _mesh()), _meshDefaultRows);
    });

    test('a mesh with no advertised address', () {
      expect(meshRows(_l, _mesh(advertisedAddr: '')), [
        ('Advertised', '-'),
        ..._meshDefaultRows.skip(1),
      ]);
    });

    test('a mesh with no channels', () {
      expect(meshRows(_l, _mesh(channels: const [])), [
        ..._meshDefaultRows.take(4),
        ('Channels', '-'),
        ..._meshDefaultRows.skip(5),
      ]);
    });

    test('a library read on a DM panel', () {
      final info = MossLibraryInfo(
        version: 'v0.8.30',
        peerRttMs: BigInt.from(42),
        logPath: '/data/mosh/logs/mosh.log',
      );
      expect(
          meshRows(_l, _mesh(), libraryInfo: info, peerAccountId: 'peer-cdcd'),
          [
            ..._meshDefaultRows,
            ('Library version', 'v0.8.30'),
            ('Peer RTT', '42 ms'),
            ('Field log', '/data/mosh/logs/mosh.log'),
          ]);
    });

    test('a library read with no RTT and no field log yet', () {
      const info =
          MossLibraryInfo(version: 'v0.8.30', peerRttMs: null, logPath: null);
      expect(
          meshRows(_l, _mesh(), libraryInfo: info, peerAccountId: 'peer-cdcd'),
          [
            ..._meshDefaultRows,
            ('Library version', 'v0.8.30'),
            ('Peer RTT', 'unknown'),
            ('Field log', '-'),
          ]);
    });

    test('a library read on a panel with no peer', () {
      final info = MossLibraryInfo(
        version: 'v0.8.30',
        peerRttMs: BigInt.from(42),
        logPath: '/data/mosh/logs/mosh.log',
      );
      expect(meshRows(_l, _mesh(), libraryInfo: info), [
        ..._meshDefaultRows,
        ('Library version', 'v0.8.30'),
        ('Field log', '/data/mosh/logs/mosh.log'),
      ]);
    });
  });
}
