import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/features/conversation/dm_state.dart';
import 'package:mosh/src/rust/api/diagnostics.dart' show MossLibraryInfo;
import 'package:mosh/src/rust/conversation/mesh.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart';
import 'package:mosh/src/util/format.dart';

/// The Conversation details of a private chat, as `SessionDiagnostics`
/// lists them: what is not known yet reads as such instead of a blank.
List<(String, String)> sessionDetailRows(
        AppLocalizations l, SessionSnapshot session) =>
    [
      (
        l.diagRowPeer,
        session.peerDisplayName.isNotEmpty
            ? session.peerDisplayName
            : l.diagPeerUnknown
      ),
      (l.diagRowMlsState, dmStateLabel(l, session.state)),
      (l.diagRowTransport, transportLabel(l, session.transport)),
      (
        l.diagRowPeerId,
        session.peerAccountId == null
            ? l.diagPeerIdUnknown
            : shorten(session.peerAccountId!, 8)
      ),
      (
        l.diagRowLastConnect,
        switch (session.lastConnectOutcome) {
          null => l.diagConnectNotYet,
          ConnectOutcome.requested => l.diagConnectRequested,
          ConnectOutcome.failed => l.diagConnectFailed,
        }
      ),
      (l.diagRowRole, session.role),
      (l.diagRowDisplay, session.displayName),
      (l.diagSessionLabel, shorten(session.sessionId, 14)),
    ];

/// The Moss network rows of a booted mesh, then the library rows when
/// [libraryInfo] was read. [peerAccountId] is the DM counterpart: only a DM
/// panel has one, and only then does the Peer RTT row mean anything.
List<(String, String)> meshRows(
  AppLocalizations l,
  MeshInfo m, {
  MossLibraryInfo? libraryInfo,
  String? peerAccountId,
}) =>
    [
      (
        l.diagRowAdvertised,
        m.advertisedAddr.isNotEmpty ? m.advertisedAddr : '-'
      ),
      (l.diagRowListenPort, m.listenPort.toString()),
      (l.diagRowKnownPeers, m.knownPeerCount.toString()),
      (l.diagRowRelayRoutes, m.relayRouteCount.toString()),
      (
        l.diagRowChannels,
        m.channels.isNotEmpty ? m.channels.length.toString() : '-'
      ),
      (l.diagRowMeshId, shorten(m.meshId, 14)),
      (l.diagRowPublicKey, shorten(m.publicKey, 12)),
      ..._libraryRows(l, libraryInfo, peerAccountId),
    ];

/// Peer RTT is meaningful only for the active DM counterpart.
List<(String, String)> _libraryRows(
    AppLocalizations l, MossLibraryInfo? libraryInfo, String? peerAccountId) {
  final info = libraryInfo;
  if (info == null) return const [];
  return [
    (l.diagRowLibraryVersion, info.version),
    if (peerAccountId != null)
      (
        l.diagRowPeerRtt,
        info.peerRttMs == null ? l.diagRttUnknown : '${info.peerRttMs} ms'
      ),
    (l.diagRowLogPath, info.logPath ?? '-'),
  ];
}
