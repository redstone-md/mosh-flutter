import 'package:mosh/l10n/app_localizations.dart';
import 'package:mosh/src/rust/private_dm_runtime/contracts.dart'
    show DmSessionState;
import 'package:mosh/src/rust/private_dm_runtime/transport.dart'
    show PeerTransport;

/// The short label: a rail badge, a state pill, a diagnostics row.
String dmStateLabel(AppLocalizations l, DmSessionState state) =>
    switch (state) {
      DmSessionState.pending => l.dmStateWaiting,
      DmSessionState.handshaking => l.stateOffline,
      DmSessionState.connected => l.stateReady,
    };

/// The one line the chat header shows: the short label, and for a connected
/// chat the path next to it, so the reader knows why a chat may be slower
/// and whether the contact sees their IP (MOSH-175). A connected contact
/// with no direct or relayed path still talks: gossip carries the chat
/// through other peers, so the line says that instead of "no path". An
/// [anonymous] chat has no such fallback: it waits for Tor, and says so
/// when Tor failed to start.
String dmHeaderLine(
  AppLocalizations l,
  DmSessionState state,
  PeerTransport transport, {
  bool anonymous = false,
  bool torFailed = false,
}) {
  if (anonymous && torFailed && transport == PeerTransport.none) {
    return l.dmTorFailed;
  }
  final label = dmStateLabel(l, state);
  return switch (state) {
    DmSessionState.pending || DmSessionState.handshaking => label,
    DmSessionState.connected =>
      '$label, ${_connectedVia(l, transport, anonymous)}',
  };
}

String _connectedVia(
        AppLocalizations l, PeerTransport transport, bool anonymous) =>
    switch (transport) {
      PeerTransport.none => anonymous ? l.transportNone : l.transportMesh,
      PeerTransport.direct => l.transportDirectExposed,
      _ => transportLabel(l, transport),
    };

String transportLabel(AppLocalizations l, PeerTransport transport) =>
    switch (transport) {
      PeerTransport.direct => l.transportDirect,
      PeerTransport.relayed => l.transportRelayed,
      PeerTransport.tor => l.transportTor,
      PeerTransport.none => l.transportNone,
    };

/// The pill tone the shared chrome understands: `ready` for a proven
/// connection, `waiting` for either state short of it.
String dmPillState(DmSessionState state) =>
    state == DmSessionState.connected ? 'ready' : 'waiting';
